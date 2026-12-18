#![forbid(unsafe_code)]

//! Safe Rust GPU execution logic for Skia Ganesh Direct3D 12 (`P6B.6`).
//!
//! Replaces the 11 Ganesh D3D12 GPU execution C++ files:
//! - `GrD3DGpu.cpp`
//! - `GrD3DCommandList.cpp`
//! - `GrD3DCommandSignature.cpp`
//! - `GrD3DDirectContext.cpp`
//! - `GrD3DOpsRenderPass.cpp`
//! - `GrD3DPipelineState.cpp`
//! - `GrD3DPipelineStateBuilder.cpp`
//! - `GrD3DPipelineStateDataManager.cpp`
//! - `GrD3DRenderTarget.cpp`
//! - `GrD3DResourceProvider.cpp`
//! - `GrD3DSemaphore.cpp`

pub mod command_list;
pub mod command_signature;
pub mod d3d_constants;
pub mod gpu_exec;
pub mod ops_render_pass;
pub mod pipeline_builder;
pub mod render_target;
pub mod resource_provider;

#[cfg(test)]
mod tests {
    use super::command_list::*;
    use super::command_signature::*;
    use super::d3d_constants::*;
    use super::gpu_exec::*;
    use super::ops_render_pass::*;
    use super::pipeline_builder::*;
    use super::render_target::*;
    use super::resource_provider::*;
    use skia_rs_ganesh_d3d_core::types::{GrMipmapStatus, SWIZZLE_000R, SWIZZLE_RGBA};

    #[test]
    fn command_signature_indexed_and_non_indexed() {
        let draw = plan_command_signature(false, 0);
        assert_eq!(draw.argument_type, D3D12_INDIRECT_ARGUMENT_TYPE_DRAW);
        assert_eq!(draw.byte_stride, D3D12_DRAW_ARGUMENTS_BYTE_STRIDE);
        assert_eq!(draw.vertex_buffer_slot, 0);
        assert_eq!(draw.num_argument_descs, 1);
        assert_eq!(draw.node_mask, 0);

        let indexed = plan_command_signature(true, 2);
        assert_eq!(
            indexed.argument_type,
            D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED
        );
        assert_eq!(
            indexed.byte_stride,
            D3D12_DRAW_INDEXED_ARGUMENTS_BYTE_STRIDE
        );
        assert_eq!(indexed.vertex_buffer_slot, 2);

        assert!(command_signature_is_compatible(true, 2, true, 2));
        assert!(!command_signature_is_compatible(true, 2, false, 2));
        assert!(!command_signature_is_compatible(true, 2, true, 0));
    }

    #[test]
    fn command_list_barriers_and_lifecycle() {
        let mut cl = CommandListState::new(true);
        assert!(cl.is_active());
        assert!(!cl.has_work());
        assert_eq!(cl.plan_submit(), CommandListSubmitResult::NoWork);

        cl.push_transition_barrier(
            0x1000,
            D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        cl.push_uav_barrier(0x2000);
        cl.push_aliasing_barrier(0x3000, 0x4000);

        assert!(cl.has_work());
        assert_eq!(cl.plan_submit(), CommandListSubmitResult::Success);
        assert_eq!(cl.pending_barriers().len(), 3);
        assert_eq!(
            cl.pending_barriers()[0].barrier_type,
            D3D12_RESOURCE_BARRIER_TYPE_TRANSITION
        );
        assert_eq!(
            cl.pending_barriers()[1].barrier_type,
            D3D12_RESOURCE_BARRIER_TYPE_UAV
        );
        assert_eq!(
            cl.pending_barriers()[2].barrier_type,
            D3D12_RESOURCE_BARRIER_TYPE_ALIASING
        );
        assert_eq!(cl.pending_barriers()[2].resource_ptr, 0x3000);
        assert_eq!(cl.pending_barriers()[2].resource_after_ptr, 0x4000);

        assert_eq!(cl.begin_adding_work(), 3);
        cl.clear_barriers();
        assert_eq!(cl.pending_barriers().len(), 0);

        assert_eq!(cl.begin_close(), 0);
        cl.finish_close();
        assert!(!cl.is_active());

        cl.reset();
        assert!(cl.is_active());
        assert!(!cl.has_work());
        assert_eq!(cl.plan_submit(), CommandListSubmitResult::NoWork);
    }

    #[test]
    fn command_list_binding_deduplication_and_root_sig_invalidation() {
        let mut cl = CommandListState::new(false);

        assert!(cl.try_bind_pipeline(0x111));
        assert!(!cl.try_bind_pipeline(0x111));
        assert!(cl.try_bind_pipeline(0x222));

        // Binding a graphics root signature resets descriptor table cache
        assert!(cl.try_bind_graphics_root_signature(0xAAA));
        assert!(!cl.try_bind_graphics_root_signature(0xAAA));
        assert!(cl.try_bind_graphics_desc_table(1, 0x9000));
        assert!(!cl.try_bind_graphics_desc_table(1, 0x9000));
        assert!(cl.try_bind_graphics_root_signature(0xBBB));
        // Must re-bind after root signature change!
        assert!(cl.try_bind_graphics_desc_table(1, 0x9000));

        // Same for compute root signature
        assert!(cl.try_bind_compute_root_signature(0xCCC));
        assert!(cl.try_bind_compute_desc_table(2, 0x8000));
        assert!(!cl.try_bind_compute_desc_table(2, 0x8000));
        assert!(cl.try_bind_compute_root_signature(0xDDD));
        assert!(cl.try_bind_compute_desc_table(2, 0x8000));

        // Out-of-range param index safely returns false
        assert!(!cl.try_bind_graphics_desc_table(99, 0x1234));
        assert!(!cl.try_bind_compute_desc_table(99, 0x1234));

        // Vertex / instance / index buffers & CBVs & heaps
        assert!(cl.try_bind_vertex_buffers(0x10, 16, 0x20, 32));
        assert!(!cl.try_bind_vertex_buffers(0x10, 16, 0x20, 32));
        assert!(cl.try_bind_vertex_buffers(0x10, 24, 0x20, 32));

        assert!(cl.try_bind_index_buffer(0x30));
        assert!(!cl.try_bind_index_buffer(0x30));

        assert!(cl.try_bind_graphics_cbv(0, 0x50000));
        assert!(!cl.try_bind_graphics_cbv(0, 0x50000));
        assert!(cl.try_bind_compute_cbv(0, 0x60000));
        assert!(!cl.try_bind_compute_cbv(0, 0x60000));

        assert!(cl.try_bind_descriptor_heaps(0x1, 0x2));
        assert!(!cl.try_bind_descriptor_heaps(0x1, 0x2));
        assert!(cl.try_bind_descriptor_heaps(0x1, 0x3));

        // Reset clears all caches
        cl.reset();
        assert!(cl.try_bind_pipeline(0x222));
        assert!(cl.try_bind_index_buffer(0x30));
        assert!(cl.try_bind_descriptor_heaps(0x1, 0x3));
    }

    #[test]
    fn command_list_copy_and_resolve_modes() {
        assert_eq!(
            plan_copy_buffer_to_buffer(1024, 1024, 1024),
            BufferCopyMode::CopyResource
        );
        assert_eq!(
            plan_copy_buffer_to_buffer(2048, 1024, 1024),
            BufferCopyMode::CopyBufferRegion
        );
        assert_eq!(
            plan_copy_buffer_to_buffer(1024, 1024, 512),
            BufferCopyMode::CopyBufferRegion
        );

        assert_eq!(
            plan_copy_texture_to_texture(u32::MAX),
            TextureCopyMode::CopyResource
        );
        assert_eq!(
            plan_copy_texture_to_texture(0),
            TextureCopyMode::CopyTextureRegion
        );

        assert_eq!(
            plan_resolve_subresource(true, true),
            ResolveSubresourceMode::ResolveSubresourceRegion
        );
        assert_eq!(
            plan_resolve_subresource(true, false),
            ResolveSubresourceMode::ResolveSubresource
        );
        assert_eq!(
            plan_resolve_subresource(false, true),
            ResolveSubresourceMode::ResolveSubresource
        );

        assert!(!should_release_tracked_resources(0, 0));
        assert!(should_release_tracked_resources(1, 0));
        assert!(should_release_tracked_resources(0, 2));
    }

    #[test]
    fn vertex_attrib_formats_and_input_layout() {
        assert_eq!(
            attrib_type_to_dxgi_format(GrVertexAttribType::Float2),
            DXGI_FORMAT_R32G32_FLOAT
        );
        assert_eq!(
            attrib_type_to_dxgi_format(GrVertexAttribType::UByte4Norm),
            DXGI_FORMAT_R8G8B8A8_UNORM
        );
        assert_eq!(
            attrib_type_to_dxgi_format(GrVertexAttribType::UShort4Norm),
            DXGI_FORMAT_R16G16B16A16_UNORM
        );
        // Every enum discriminant 0..=25 maps to a known non-UNKNOWN DXGI format
        for i in 0..=25 {
            let t = GrVertexAttribType::from_i32(i).expect("valid attrib");
            assert_ne!(attrib_type_to_dxgi_format(t), DXGI_FORMAT_UNKNOWN);
        }

        // Mixed vertex + instance layout: vertex on slot 0, instance on slot 1
        let layout = build_vertex_input_layout(&[
            VertexAttribInput {
                cpu_type: GrVertexAttribType::Float2 as i32,
                offset: 0,
                is_instance: false,
            },
            VertexAttribInput {
                cpu_type: GrVertexAttribType::UByte4Norm as i32,
                offset: 8,
                is_instance: false,
            },
            VertexAttribInput {
                cpu_type: GrVertexAttribType::Float4 as i32,
                offset: 0,
                is_instance: true,
            },
        ]);
        assert_eq!(layout.len(), 3);
        assert_eq!(layout[0].semantic_index, 0);
        assert_eq!(layout[0].input_slot, 0);
        assert_eq!(
            layout[0].input_slot_class,
            D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA
        );
        assert_eq!(layout[0].instance_data_step_rate, 0);

        assert_eq!(layout[1].semantic_index, 1);
        assert_eq!(layout[1].input_slot, 0);
        assert_eq!(layout[1].aligned_byte_offset, 8);

        assert_eq!(layout[2].semantic_index, 2);
        assert_eq!(layout[2].input_slot, 1);
        assert_eq!(
            layout[2].input_slot_class,
            D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA
        );
        assert_eq!(layout[2].instance_data_step_rate, 1);

        // Instance-only layout puts instance attributes on slot 0!
        let inst_only = build_vertex_input_layout(&[VertexAttribInput {
            cpu_type: GrVertexAttribType::Float4 as i32,
            offset: 0,
            is_instance: true,
        }]);
        assert_eq!(inst_only[0].input_slot, 0);
        assert_eq!(inst_only[0].semantic_index, 0);
    }

    #[test]
    fn blend_rasterizer_and_depth_stencil_states() {
        // SrcOver: One, ISA -> blend enabled
        let src_over = build_blend_desc(BlendEquation::Add, BlendCoeff::One, BlendCoeff::ISA, true);
        assert!(src_over.blend_enable);
        assert_eq!(src_over.src_blend, D3D12_BLEND_ONE);
        assert_eq!(src_over.dest_blend, D3D12_BLEND_INV_SRC_ALPHA);
        assert_eq!(src_over.src_blend_alpha, D3D12_BLEND_ONE);
        assert_eq!(src_over.dest_blend_alpha, D3D12_BLEND_INV_SRC_ALPHA);
        assert_eq!(src_over.blend_op, D3D12_BLEND_OP_ADD);
        assert_eq!(src_over.render_target_write_mask, D3D12_COLOR_WRITE_ENABLE_ALL);

        // Src: One, Zero -> blend disabled
        let src = build_blend_desc(BlendEquation::Add, BlendCoeff::One, BlendCoeff::Zero, false);
        assert!(!src.blend_enable);
        assert_eq!(src.render_target_write_mask, 0);

        // Alpha slot maps color coeffs (SC, DC, S2C) to alpha versions
        let color_blend =
            build_blend_desc(BlendEquation::ReverseSubtract, BlendCoeff::SC, BlendCoeff::IDC, true);
        assert_eq!(color_blend.src_blend, D3D12_BLEND_SRC_COLOR);
        assert_eq!(color_blend.src_blend_alpha, D3D12_BLEND_SRC_ALPHA);
        assert_eq!(color_blend.dest_blend, D3D12_BLEND_INV_DEST_COLOR);
        assert_eq!(color_blend.dest_blend_alpha, D3D12_BLEND_INV_DEST_ALPHA);
        assert_eq!(color_blend.blend_op, D3D12_BLEND_OP_REV_SUBTRACT);
        assert_eq!(color_blend.blend_op_alpha, D3D12_BLEND_OP_REV_SUBTRACT);

        // Rasterizer
        let rast_solid = build_rasterizer_desc(false, false, true);
        assert_eq!(rast_solid.fill_mode, D3D12_FILL_MODE_SOLID);
        assert_eq!(rast_solid.cull_mode, D3D12_CULL_MODE_NONE);
        assert!(rast_solid.front_counter_clockwise);
        assert!(rast_solid.multisample_enable);

        let rast_wire = build_rasterizer_desc(false, true, false);
        assert_eq!(rast_wire.fill_mode, D3D12_FILL_MODE_WIREFRAME);
        assert!(!rast_wire.multisample_enable);

        // Depth-stencil disabled, single-sided, two-sided
        let ds_off = build_depth_stencil_desc(
            true,
            false,
            StencilFaceInput::default(),
            StencilFaceInput::default(),
        );
        assert!(!ds_off.depth_enable);
        assert!(!ds_off.stencil_enable);

        let front = StencilFaceInput {
            test_mask: 0xFF,
            write_mask: 0x7F,
            fail_op: GrStencilOp::Keep as u8,
            pass_op: GrStencilOp::IncWrap as u8,
            test: GrStencilTest::Equal as u16,
        };
        let back = StencilFaceInput {
            test_mask: 0xFF,
            write_mask: 0x7F,
            fail_op: GrStencilOp::Zero as u8,
            pass_op: GrStencilOp::DecClamp as u8,
            test: GrStencilTest::NotEqual as u16,
        };
        let ds_single = build_depth_stencil_desc(false, false, front, back);
        assert!(ds_single.stencil_enable);
        assert_eq!(ds_single.stencil_read_mask, 0xFF);
        assert_eq!(ds_single.stencil_write_mask, 0x7F);
        assert_eq!(ds_single.front_face, ds_single.back_face);
        assert_eq!(ds_single.front_face.stencil_pass_op, D3D12_STENCIL_OP_INCR);
        assert_eq!(ds_single.front_face.stencil_func, D3D12_COMPARISON_FUNC_EQUAL);

        let ds_two = build_depth_stencil_desc(false, true, front, back);
        assert_ne!(ds_two.front_face, ds_two.back_face);
        assert_eq!(ds_two.back_face.stencil_fail_op, D3D12_STENCIL_OP_ZERO);
        assert_eq!(ds_two.back_face.stencil_pass_op, D3D12_STENCIL_OP_DECR_SAT);
        assert_eq!(ds_two.back_face.stencil_func, D3D12_COMPARISON_FUNC_NOT_EQUAL);
    }

    #[test]
    fn hlsl_compile_and_rt_uniforms_and_constants_alignment() {
        let vs_dbg = plan_hlsl_compile(ShaderProgramKind::Vertex, true);
        assert_eq!(vs_dbg.target_profile, "vs_5_1\0");
        assert_eq!(
            vs_dbg.compile_flags,
            D3DCOMPILE_DEBUG | D3DCOMPILE_SKIP_OPTIMIZATION | D3DCOMPILE_PACK_MATRIX_ROW_MAJOR
        );

        let ps_rel = plan_hlsl_compile(ShaderProgramKind::Fragment, false);
        assert_eq!(ps_rel.target_profile, "ps_5_1\0");
        assert_eq!(ps_rel.compile_flags, D3DCOMPILE_PACK_MATRIX_ROW_MAJOR);

        let cs_rel = plan_hlsl_compile(ShaderProgramKind::Compute, false);
        assert_eq!(cs_rel.target_profile, "cs_5_1\0");
        assert_eq!(cs_rel.compile_flags, 0);

        assert_eq!(
            plan_shader_cache_load(HLSL_CACHE_TAG),
            ShaderCacheLoadMode::TryLoadHlsl
        );
        assert_eq!(
            plan_shader_cache_load(SKSL_CACHE_TAG),
            ShaderCacheLoadMode::TryLoadSksl
        );
        assert_eq!(
            plan_shader_cache_load(0),
            ShaderCacheLoadMode::CompileFromGeneratedSksl
        );
        assert_eq!(select_shader_cache_store_tag(true), SKSL_CACHE_TAG);
        assert_eq!(select_shader_cache_store_tag(false), HLSL_CACHE_TAG);

        // RT adjust & RT flip: TopLeft flips Y in NDC and does NOT flip frag coord
        let u_tl = compute_rt_uniforms(-1, -1, -1, 100, 200, GrSurfaceOrigin::TopLeft);
        assert!(u_tl.changed);
        assert!((u_tl.rt_adjust[0] - 0.02).abs() < 1e-6);
        assert_eq!(u_tl.rt_adjust[1], -1.0);
        assert!((u_tl.rt_adjust[2] - (-0.01)).abs() < 1e-6);
        assert_eq!(u_tl.rt_adjust[3], 1.0);
        assert_eq!(u_tl.rt_flip, [0.0, 1.0]);

        // No-op when unchanged
        let u_same = compute_rt_uniforms(100, 200, 0, 100, 200, GrSurfaceOrigin::TopLeft);
        assert!(!u_same.changed);

        // BottomLeft does not flip Y in NDC and flips frag coord by height
        let u_bl = compute_rt_uniforms(100, 200, 0, 100, 200, GrSurfaceOrigin::BottomLeft);
        assert!(u_bl.changed);
        assert!((u_bl.rt_adjust[2] - 0.01).abs() < 1e-6);
        assert_eq!(u_bl.rt_adjust[3], -1.0);
        assert_eq!(u_bl.rt_flip, [200.0, -1.0]);

        // Constant buffer 256-byte alignment
        assert_eq!(align_constant_buffer_size(0), 0);
        assert_eq!(align_constant_buffer_size(1), 256);
        assert_eq!(align_constant_buffer_size(256), 256);
        assert_eq!(align_constant_buffer_size(257), 512);
    }

    #[test]
    fn ops_render_pass_math_and_state() {
        let begin = plan_ops_render_pass_begin(
            4,
            true,
            GrLoadOp::Clear,
            [0.2, 0.4, 0.6, 1.0],
            GrLoadOp::Clear,
        );
        assert!(begin.use_msaa_resource);
        assert!(begin.clear_color_rtv);
        assert!(begin.transition_stencil_depth_write);
        assert!(begin.clear_stencil_dsv);

        // Blend factor swizzling
        let bf_none = compute_blend_factor(
            BlendCoeff::One,
            BlendCoeff::ISA,
            [0.1, 0.2, 0.3, 0.4],
            SWIZZLE_RGBA,
        );
        assert_eq!(bf_none, [0.0, 0.0, 0.0, 0.0]);

        const SWIZZLE_BGRA: u16 = 0x3012;
        let bf_bgra = compute_blend_factor(
            BlendCoeff::ConstC,
            BlendCoeff::Zero,
            [0.1, 0.2, 0.3, 0.4],
            SWIZZLE_BGRA,
        );
        assert_eq!(bf_bgra, [0.3, 0.2, 0.1, 0.4]);

        let bf_000r = compute_blend_factor(
            BlendCoeff::Zero,
            BlendCoeff::IConstC,
            [0.5, 0.2, 0.3, 0.4],
            SWIZZLE_000R,
        );
        assert_eq!(bf_000r, [0.0, 0.0, 0.0, 0.5]);

        // Scissor top-left vs bottom-left flip
        let sc_tl = compute_d3d_scissor_rect(
            100,
            GrSurfaceOrigin::TopLeft,
            IRect::new(10, 20, 50, 60),
        );
        assert_eq!(
            sc_tl,
            D3dRect {
                left: 10,
                top: 20,
                right: 50,
                bottom: 60
            }
        );

        let sc_bl = compute_d3d_scissor_rect(
            100,
            GrSurfaceOrigin::BottomLeft,
            IRect::new(10, 20, 50, 60),
        );
        assert_eq!(
            sc_bl,
            D3dRect {
                left: 10,
                top: 40,
                right: 50,
                bottom: 80
            }
        );

        // Clear rect with scissor disabled vs enabled bottom-left
        let clr_full = compute_d3d_clear_rect(
            false,
            IRect::new(5, 5, 10, 10),
            320,
            240,
            GrSurfaceOrigin::BottomLeft,
        );
        assert_eq!(
            clr_full,
            D3dRect {
                left: 0,
                top: 0,
                right: 320,
                bottom: 240
            }
        );
        let clr_sub = compute_d3d_clear_rect(
            true,
            IRect::new(10, 20, 30, 50),
            320,
            240,
            GrSurfaceOrigin::BottomLeft,
        );
        assert_eq!(
            clr_sub,
            D3dRect {
                left: 10,
                top: 190,
                right: 30,
                bottom: 220
            }
        );

        // Stencil clip clear bit
        assert_eq!(compute_stencil_clip_clear_value(8, false), 0);
        assert_eq!(compute_stencil_clip_clear_value(8, true), 0x80);

        // Pipeline bounds intersection + roundOut
        let pb = compute_pipeline_bounds(
            IRect::new(0, 0, 100, 100),
            FRect {
                left: 10.3,
                top: 20.7,
                right: 50.2,
                bottom: 120.0,
            },
            IRect::new(15, 0, 60, 80),
        );
        assert_eq!(pb, IRect::new(15, 20, 51, 80));

        // Topology mapping
        assert_eq!(
            primitive_type_to_d3d_topology(GrPrimitiveType::Triangles),
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST
        );
        assert_eq!(
            primitive_type_to_d3d_topology(GrPrimitiveType::LineStrip),
            D3D_PRIMITIVE_TOPOLOGY_LINESTRIP
        );
    }

    #[test]
    fn render_target_wrapping_key_and_labels() {
        let same = plan_wrapped_render_target(4, 4);
        assert!(same.is_valid);
        assert!(!same.needs_msaa_surface);

        let msaa = plan_wrapped_render_target(4, 1);
        assert!(msaa.is_valid);
        assert!(msaa.needs_msaa_surface);
        assert_eq!(msaa.msaa_clear_color, [1.0, 1.0, 1.0, 1.0]);

        let invalid = plan_wrapped_render_target(4, 2);
        assert!(!invalid.is_valid);

        let key = gen_render_target_key(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4,
            20,
            DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        );
        assert_eq!(
            key,
            [
                DXGI_FORMAT_R8G8B8A8_UNORM,
                4,
                20,
                DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN
            ]
        );

        assert_eq!(compute_rt_memory_samples(1), 1);
        assert_eq!(compute_rt_memory_samples(4), 5);

        let (m, r) = format_render_target_labels_utf16(b"Canvas", true);
        assert_eq!(String::from_utf16(&m).unwrap(), "_Skia_MSAA_Canvas");
        assert_eq!(String::from_utf16(&r).unwrap(), "_Skia_Resolve_Canvas");

        let (p, empty) = format_render_target_labels_utf16(b"Canvas", false);
        assert_eq!(String::from_utf16(&p).unwrap(), "_Skia_Canvas");
        assert!(empty.is_empty());
    }

    #[test]
    fn resource_provider_samplers_and_lru_cache() {
        let s_point = plan_sampler_desc(
            SamplerWrapMode::Clamp,
            SamplerWrapMode::Repeat,
            SamplerFilter::Nearest,
            SamplerMipmapMode::None,
            false,
            1,
        );
        assert_eq!(s_point.filter, D3D12_FILTER_MIN_MAG_MIP_POINT);
        assert_eq!(s_point.max_lod, 0.0);
        assert_eq!(s_point.address_mode_u, D3D12_TEXTURE_ADDRESS_MODE_CLAMP);
        assert_eq!(s_point.address_mode_v, D3D12_TEXTURE_ADDRESS_MODE_WRAP);

        let s_trilinear = plan_sampler_desc(
            SamplerWrapMode::MirrorRepeat,
            SamplerWrapMode::ClampToBorder,
            SamplerFilter::Linear,
            SamplerMipmapMode::Linear,
            false,
            1,
        );
        assert_eq!(s_trilinear.filter, D3D12_FILTER_MIN_MAG_MIP_LINEAR);
        assert_eq!(s_trilinear.max_lod, f32::MAX);
        assert_eq!(s_trilinear.address_mode_u, D3D12_TEXTURE_ADDRESS_MODE_MIRROR);
        assert_eq!(s_trilinear.address_mode_v, D3D12_TEXTURE_ADDRESS_MODE_BORDER);

        let s_aniso = plan_sampler_desc(
            SamplerWrapMode::Clamp,
            SamplerWrapMode::Clamp,
            SamplerFilter::Linear,
            SamplerMipmapMode::Linear,
            true,
            8,
        );
        assert_eq!(s_aniso.filter, D3D12_FILTER_ANISOTROPIC);
        assert_eq!(s_aniso.max_anisotropy, 8);

        // LRU cache behavior
        let mut lru = DescriptorTableLruCache::new(2);
        assert_eq!(lru.insert(vec![10, 20], 1), None);
        assert_eq!(lru.insert(vec![30, 40], 2), None);
        // Touch [10, 20] so [30, 40] becomes LRU
        assert_eq!(lru.find(&[10, 20]), Some(1));
        assert_eq!(lru.insert(vec![50], 3), Some(2));
        assert_eq!(lru.find(&[30, 40]), None);
        assert_eq!(lru.find(&[50]), Some(3));
        let released = lru.release();
        assert_eq!(released.len(), 2);
        assert!(lru.is_empty());

        // Mipmap compute shader source is non-empty and NUL-terminated
        assert!(MIPMAP_COMPUTE_SHADER_HLSL.ends_with('\0'));
        assert!(MIPMAP_COMPUTE_SHADER_HLSL.contains("[numthreads(8, 8, 1)]"));
    }

    #[test]
    fn gpu_submission_fence_tracker_and_mipmap_planning() {
        let mut tracker = GpuSubmissionTracker::new();
        assert_eq!(tracker.current_fence_value(), 0);
        assert!(!tracker.needs_wait_for_queue(0));

        // NoWork with force sync
        let no_work = tracker.on_command_list_submitted(CommandListSubmitResult::NoWork, true, 1);
        assert!(no_work.return_value);
        assert!(!no_work.signal_fence);
        assert!(no_work.wait_for_queue);
        assert!(no_work.check_finished_command_lists);
        assert!(!no_work.replace_current_command_list);

        // Submit 3 command lists
        let s1 = tracker.on_command_list_submitted(CommandListSubmitResult::Success, false, 101);
        assert_eq!(s1.new_fence_value, 1);
        assert!(s1.mark_pipeline_uniforms_dirty);
        let s2 = tracker.on_command_list_submitted(CommandListSubmitResult::Success, false, 102);
        assert_eq!(s2.new_fence_value, 2);
        let s3 = tracker.on_command_list_submitted(CommandListSubmitResult::Success, true, 103);
        assert_eq!(s3.new_fence_value, 3);
        assert!(s3.wait_for_queue);

        assert_eq!(tracker.newest_outstanding_id(), Some(103));
        assert!(tracker.needs_wait_for_queue(2));
        assert!(!tracker.needs_wait_for_queue(3));

        // GPU finishes up to fence 2 -> pops 101, 102 in FIFO order; leaves 103
        assert_eq!(tracker.collect_finished(2), vec![101, 102]);
        assert_eq!(tracker.outstanding_len(), 1);
        assert_eq!(tracker.drain_all(), vec![103]);
        assert_eq!(tracker.outstanding_len(), 0);

        // Failure case
        let fail = tracker.on_command_list_submitted(CommandListSubmitResult::Failure, false, 104);
        assert!(!fail.return_value);
        assert!(fail.replace_current_command_list);
        assert!(!fail.signal_fence);

        // Semaphore plan
        let sem = plan_semaphore_create();
        assert_eq!(sem.initial_fence_value, 0);
        assert_eq!(sem.fence_flags, D3D12_FENCE_FLAG_NONE);
        assert_eq!(sem.signal_value, 1);

        // Mipmap level counts & steps
        assert_eq!(compute_mipmap_level_count(256, 128, false), 1);
        assert_eq!(compute_mipmap_level_count(256, 128, true), 9);
        assert_eq!(compute_mipmap_level_count(1, 1, true), 1);

        let setup_bgra = plan_mipmap_gen_setup(
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D12_RESOURCE_FLAG_NONE,
            D3D12_TEXTURE_LAYOUT_UNKNOWN,
            true,
            true,
            false,
            true,
        );
        assert_eq!(setup_bgra.strategy, MipmapUavStrategy::AliasBgraToRgbaUav);
        assert_eq!(setup_bgra.uav_format, DXGI_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(
            setup_bgra.uav_layout,
            D3D12_TEXTURE_LAYOUT_64KB_STANDARD_SWIZZLE
        );
        assert_ne!(
            setup_bgra.uav_flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            0
        );

        let steps = plan_mipmap_level_steps(10, 6, 4);
        assert_eq!(steps.len(), 3);
        // Level 1: 5x3 -> both odd > 1 -> sampleMode 1
        assert_eq!((steps[0].width, steps[0].height, steps[0].sample_mode), (5, 3, 1));
        assert_eq!((steps[0].dispatch_x, steps[0].dispatch_y), (1, 1));
        // Level 2: 2x1 -> neither odd > 1 -> sampleMode 0
        assert_eq!((steps[1].width, steps[1].height, steps[1].sample_mode), (2, 1, 0));
        // Level 3: 1x1 -> sampleMode 0
        assert_eq!((steps[2].width, steps[2].height, steps[2].sample_mode), (1, 1, 0));

        // Copy strategy & transfer alignment & texture status
        assert_eq!(
            plan_copy_surface(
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
            ),
            SurfaceCopyStrategy::Resolve
        );
        assert_eq!(
            plan_copy_surface(
                64,
                64,
                64,
                64,
                false,
                false,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                1,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                1
            ),
            SurfaceCopyStrategy::CopyTexture
        );
        assert_eq!(
            plan_copy_surface(
                64,
                64,
                32,
                64,
                false,
                false,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                1,
                DXGI_FORMAT_R8G8B8A8_UNORM,
                1
            ),
            SurfaceCopyStrategy::Unsupported
        );
        assert!(is_transfer_offset_aligned(0));
        assert!(is_transfer_offset_aligned(512));
        assert!(!is_transfer_offset_aligned(256));
        assert_eq!(
            compute_new_texture_mipmap_status(4, true),
            GrMipmapStatus::Valid
        );
        assert_eq!(
            compute_new_texture_mipmap_status(4, false),
            GrMipmapStatus::Dirty
        );
        assert_eq!(
            compute_new_texture_mipmap_status(1, false),
            GrMipmapStatus::NotAllocated
        );
    }

    #[test]
    fn backend_surface_texture_wrapping_and_mip_uploads() {
        let rt_plan = plan_backend_surface_texture(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            256,
            128,
            true,
            true,
            true,
            4,
            false,
            false,
            true,
            true,
        );
        assert!(rt_plan.is_valid);
        assert_eq!(rt_plan.mip_levels, 9);
        assert_eq!(rt_plan.sample_count, 4);
        assert_eq!(rt_plan.flags, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        assert_eq!(rt_plan.initial_state, D3D12_RESOURCE_STATE_RENDER_TARGET);
        assert!(rt_plan.has_clear_value);
        assert_eq!(rt_plan.clear_color, [0.0, 0.0, 0.0, 0.0]);

        // Protected mismatch fails
        let prot_fail = plan_backend_surface_texture(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            64,
            64,
            true,
            false,
            false,
            1,
            true,
            false,
            true,
            true,
        );
        assert!(!prot_fail.is_valid);

        // Wrapping validators
        assert!(validate_wrap_backend_texture(true, true, 1, false));
        assert!(!validate_wrap_backend_texture(true, true, 4, false));
        assert!(!validate_wrap_backend_texture(true, true, 1, true));
        assert!(validate_wrap_renderable_backend_texture(true, true, 1, true, false));
        assert!(!validate_wrap_renderable_backend_texture(true, true, 1, false, false));
        assert!(validate_wrap_backend_render_target(true, true, false));
        assert!(!validate_wrap_backend_render_target(false, true, false));

        // Testing-only backend texture flag check
        assert!(is_testing_only_backend_texture(true, D3D12_RESOURCE_FLAG_NONE));
        assert!(!is_testing_only_backend_texture(
            true,
            D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE
        ));
        assert!(!is_testing_only_backend_texture(false, D3D12_RESOURCE_FLAG_NONE));

        // Clear mip footprint dims
        let clear_dims = compute_clear_mip_dims(16, 8, 5);
        assert_eq!(clear_dims.len(), 4);
        assert_eq!((clear_dims[0].width, clear_dims[0].height), (8, 4));
        assert_eq!((clear_dims[1].width, clear_dims[1].height), (4, 2));
        assert_eq!((clear_dims[2].width, clear_dims[2].height), (2, 1));
        assert_eq!((clear_dims[3].width, clear_dims[3].height), (1, 1));

        // Upload mip steps
        let upload_steps = plan_upload_mip_steps(8, 4, 4, 3);
        assert_eq!(upload_steps.len(), 3);
        assert_eq!(upload_steps[0].trim_row_bytes, 32);
        assert_eq!(upload_steps[1].trim_row_bytes, 16);
        assert_eq!(upload_steps[2].trim_row_bytes, 8);
    }

    #[test]
    fn pso_meta_stencil_ref_viewport_and_cache_stats() {
        let meta = plan_graphics_pso_meta(
            GrPrimitiveType::TriangleStrip as u8,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            20,
            4,
            DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        );
        assert_eq!(meta.sample_mask, u32::MAX);
        assert_eq!(meta.primitive_topology_type, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE);
        assert_eq!(meta.num_render_targets, 1);
        assert_eq!(meta.rtv_format, DXGI_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(meta.dsv_format, 20);
        assert_eq!(meta.sample_count, 4);

        assert_eq!(compute_stencil_ref(true, false, 3, 5), None);
        assert_eq!(compute_stencil_ref(false, false, 3, 5), Some(3));
        assert_eq!(compute_stencil_ref(false, true, 3, 5), Some(5));

        let vp = compute_d3d_viewport(800, 600);
        assert_eq!(vp.top_left_x, 0.0);
        assert_eq!(vp.width, 800.0);
        assert_eq!(vp.height, 600.0);
        assert_eq!(vp.max_depth, 1.0);

        let comb = compute_combined_scissor_rect(
            100,
            GrSurfaceOrigin::TopLeft,
            IRect::new(10, 10, 50, 50),
            IRect::new(60, 60, 80, 80),
        );
        assert_eq!(comb, D3dRect { left: 0, top: 0, right: 0, bottom: 0 });

        let up_dirty = plan_constant_data_upload(true, 100, 0x1000);
        assert!(up_dirty.needs_upload);
        assert_eq!(up_dirty.aligned_size, 256);

        let mut stats = PipelineCacheStats::default();
        assert_eq!(stats.miss_percent(), 0.0);
        stats.record_request(false);
        stats.record_request(true);
        stats.record_request(true);
        stats.record_request(true);
        assert_eq!(stats.total_requests, 4);
        assert_eq!(stats.cache_misses, 1);
        assert!((stats.miss_percent() - 25.0).abs() < 1e-5);
    }
}
