#![forbid(unsafe_code)]
//! Safe Rust implementation of Ganesh Metal GPU Execution (`P6B.11`).
//!
//! Replaces 13 upstream `.mm` files:
//! - `src/gpu/ganesh/mtl/GrMtlCommandBuffer.mm`
//! - `src/gpu/ganesh/mtl/GrMtlDirectContext.mm`
//! - `src/gpu/ganesh/mtl/GrMtlGpu.mm`
//! - `src/gpu/ganesh/mtl/GrMtlOpsRenderPass.mm`
//! - `src/gpu/ganesh/mtl/GrMtlPipelineState.mm`
//! - `src/gpu/ganesh/mtl/GrMtlPipelineStateBuilder.mm`
//! - `src/gpu/ganesh/mtl/GrMtlPipelineStateDataManager.mm`
//! - `src/gpu/ganesh/mtl/GrMtlRenderTarget.mm`
//! - `src/gpu/ganesh/mtl/GrMtlResourceProvider.mm`
//! - `src/gpu/ganesh/mtl/GrMtlTrampoline.mm`
//! - `src/gpu/ganesh/mtl/GrMtlUniformHandler.mm`
//! - `src/gpu/ganesh/mtl/GrMtlVaryingHandler.mm`
//! - `src/gpu/ganesh/surface/SkSurface_GaneshMtl.mm`

pub mod command_buffer;
pub mod gpu_exec;
pub mod ops_render_pass;
pub mod pipeline_data;
pub mod pipeline_state;
pub mod render_target;
pub mod resource_provider;
pub mod surface;
pub mod uniform_handler;
pub mod varying_handler;

#[cfg(test)]
mod tests {
    use super::*;
    use command_buffer::*;
    use gpu_exec::*;
    use ops_render_pass::*;
    use pipeline_data::*;
    use pipeline_state::*;
    use render_target::*;
    use resource_provider::*;
    use skia_rs_mtl_shared::types::{
        mtl_pixel_format as pf, mtl_texture_usage, GrColorType, MtlStorageMode, MtlTextureType,
    };
    use surface::*;
    use uniform_handler::*;
    use varying_handler::*;

    #[test]
    fn command_buffer_attachment_compatibility_matrix() {
        // Matching textures, Store + Load, no self-sampling -> compatible
        let base = AttachmentCompatInput {
            first_texture_id: 100,
            second_texture_id: 100,
            first_resolve_texture_id: 0,
            second_resolve_texture_id: 0,
            first_store_action: MtlStoreAction::Store as u32,
            second_store_action: MtlStoreAction::Store as u32,
            second_load_action: MtlLoadAction::Load as u32,
            second_doesnt_sample_first: true,
            avail_macos_10_12_ios_10: true,
        };
        assert!(attachments_compatible(base));

        // Different textures -> incompatible
        assert!(!attachments_compatible(AttachmentCompatInput {
            second_texture_id: 101,
            ..base
        }));

        // Both nil textures -> compatible regardless of actions
        assert!(attachments_compatible(AttachmentCompatInput {
            first_texture_id: 0,
            second_texture_id: 0,
            second_load_action: MtlLoadAction::Clear as u32,
            second_doesnt_sample_first: false,
            ..base
        }));

        // Clear load action -> incompatible
        assert!(!attachments_compatible(AttachmentCompatInput {
            second_load_action: MtlLoadAction::Clear as u32,
            ..base
        }));

        // Self-sampling -> incompatible
        assert!(!attachments_compatible(AttachmentCompatInput {
            second_doesnt_sample_first: false,
            ..base
        }));

        // DontCare store requires first DontCare
        assert!(!attachments_compatible(AttachmentCompatInput {
            second_store_action: MtlStoreAction::DontCare as u32,
            ..base
        }));
        assert!(attachments_compatible(AttachmentCompatInput {
            first_store_action: MtlStoreAction::DontCare as u32,
            second_store_action: MtlStoreAction::DontCare as u32,
            ..base
        }));

        // Upstream `storeActionsValid` checks only `Store || DontCare` before checking
        // `second.storeAction == Store`, so `first = StoreAndMultisampleResolve` with
        // `second = Store` is incompatible even on macOS 10.12+.
        assert!(!attachments_compatible(AttachmentCompatInput {
            first_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            second_store_action: MtlStoreAction::Store as u32,
            avail_macos_10_12_ios_10: true,
            ..base
        }));
        assert!(!attachments_compatible(AttachmentCompatInput {
            first_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            second_store_action: MtlStoreAction::Store as u32,
            avail_macos_10_12_ios_10: false,
            ..base
        }));
        // `can_reuse_render_encoder` requires `has_previous_desc` and both attachments compatible.
        assert!(can_reuse_render_encoder(true, base, base));
        assert!(!can_reuse_render_encoder(false, base, base));
        assert!(!can_reuse_render_encoder(
            true,
            base,
            AttachmentCompatInput {
                second_texture_id: 999,
                ..base
            }
        ));

        // MultisampleResolve with matching resolve texture -> compatible (storeActionsValid reset)
        assert!(attachments_compatible(AttachmentCompatInput {
            first_resolve_texture_id: 200,
            second_resolve_texture_id: 200,
            first_store_action: MtlStoreAction::MultisampleResolve as u32,
            second_store_action: MtlStoreAction::MultisampleResolve as u32,
            ..base
        }));
        assert!(attachments_compatible(AttachmentCompatInput {
            first_resolve_texture_id: 200,
            second_resolve_texture_id: 200,
            first_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            second_store_action: MtlStoreAction::MultisampleResolve as u32,
            avail_macos_10_12_ios_10: true,
            ..base
        }));
        // Mismatched resolve texture -> incompatible
        assert!(!attachments_compatible(AttachmentCompatInput {
            first_resolve_texture_id: 200,
            second_resolve_texture_id: 201,
            first_store_action: MtlStoreAction::MultisampleResolve as u32,
            second_store_action: MtlStoreAction::MultisampleResolve as u32,
            ..base
        }));
        // StoreAndMultisampleResolve requires matching resolve texture and first=StoreAndMultisampleResolve
        assert!(attachments_compatible(AttachmentCompatInput {
            first_resolve_texture_id: 200,
            second_resolve_texture_id: 200,
            first_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            second_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            avail_macos_10_12_ios_10: true,
            ..base
        }));
        assert!(!attachments_compatible(AttachmentCompatInput {
            first_resolve_texture_id: 200,
            second_resolve_texture_id: 200,
            first_store_action: MtlStoreAction::MultisampleResolve as u32,
            second_store_action: MtlStoreAction::StoreAndMultisampleResolve as u32,
            avail_macos_10_12_ios_10: true,
            ..base
        }));
    }

    #[test]
    fn command_buffer_state_machine_transitions() {
        let mut cb = CommandBufferState::new();
        assert!(!cb.has_work());
        assert_eq!(cb.active_encoder(), ActiveEncoderKind::None);

        // Acquire blit encoder
        assert_eq!(
            cb.begin_blit_encoder(MtlCommandBufferStatus::NotEnqueued as u32),
            EncoderAcquireAction::EndAndCreateNew
        );
        assert!(cb.has_work());
        assert_eq!(cb.active_encoder(), ActiveEncoderKind::Blit);
        // Reacquire blit -> reuses existing
        assert_eq!(
            cb.begin_blit_encoder(MtlCommandBufferStatus::NotEnqueued as u32),
            EncoderAcquireAction::ReuseExisting
        );

        // Switch to render encoder
        assert_eq!(
            cb.begin_render_encoder(MtlCommandBufferStatus::NotEnqueued as u32, false),
            EncoderAcquireAction::EndAndCreateNew
        );
        assert_eq!(cb.active_encoder(), ActiveEncoderKind::Render);
        assert_eq!(
            cb.begin_render_encoder(MtlCommandBufferStatus::NotEnqueued as u32, true),
            EncoderAcquireAction::ReuseExisting
        );

        // Signal event ends active encoder
        assert_eq!(cb.encode_signal_event(), ActiveEncoderKind::Render);
        assert_eq!(cb.active_encoder(), ActiveEncoderKind::None);
        assert_eq!(cb.signal_events_encoded(), 1);
        assert_eq!(cb.encode_wait_for_event(), ActiveEncoderKind::None);
        assert_eq!(cb.wait_events_encoded(), 1);

        // Invalid status rejects encoder creation
        assert_eq!(
            cb.begin_blit_encoder(MtlCommandBufferStatus::Committed as u32),
            EncoderAcquireAction::InvalidState
        );

        // Track resources & callbacks
        cb.track_buffer();
        cb.track_surface();
        cb.add_finished_callback();
        assert_eq!(cb.tracked_buffers(), 1);
        assert_eq!(cb.tracked_surfaces(), 1);
        assert_eq!(cb.pending_finished_callbacks(), 1);
        cb.release_resources();
        cb.clear_finished_callbacks();
        assert_eq!(cb.tracked_buffers(), 0);
        assert_eq!(cb.pending_finished_callbacks(), 0);

        // Commit plan
        let bad_commit = cb.plan_commit(MtlCommandBufferStatus::Committed as u32, true, false);
        assert!(!bad_commit.can_commit);

        let ok_commit = cb.plan_commit(MtlCommandBufferStatus::NotEnqueued as u32, false, true);
        assert!(ok_commit.can_commit);
        assert!(!ok_commit.wait_until_completed);
        assert!(ok_commit.wait_until_scheduled);
        assert!(cb.is_committed());
        assert!(CommandBufferState::commit_succeeded(
            MtlCommandBufferStatus::Completed as u32
        ));
        assert!(!CommandBufferState::commit_succeeded(
            MtlCommandBufferStatus::Error as u32
        ));
    }

    #[test]
    fn uniform_handler_alignment_packing_and_qualifiers() {
        let mut tracker = UniformLayoutTracker::new();
        // Half (align 2, size 2) -> offset 0, next 2
        let a0 = tracker.add_uniform(SkSLType::Half, 0).unwrap();
        assert_eq!(a0.offset, 0);
        assert_eq!(a0.new_ubo_offset, 2);
        assert_eq!(a0.max_alignment_mask, 0x1);

        // Float (align 4, size 4) -> offset 4, next 8
        let a1 = tracker.add_uniform(SkSLType::Float, 0).unwrap();
        assert_eq!(a1.offset, 4);
        assert_eq!(a1.new_ubo_offset, 8);
        assert_eq!(a1.max_alignment_mask, 0x3);

        // Float3 (align 16, size 16) -> offset 16, next 32
        let a2 = tracker.add_uniform(SkSLType::Float3, 0).unwrap();
        assert_eq!(a2.offset, 16);
        assert_eq!(a2.new_ubo_offset, 32);
        assert_eq!(a2.max_alignment_mask, 0xF);

        // Half2[3] (align 4, size 4*3=12) -> offset 32, next 44
        let a3 = tracker.add_uniform(SkSLType::Half2, 3).unwrap();
        assert_eq!(a3.offset, 32);
        assert_eq!(a3.new_ubo_offset, 44);

        // Padded buffer size aligned to maxAlignment 0xF (16) -> 48
        assert_eq!(tracker.padded_buffer_size(), 48);
        assert_eq!(tracker.num_uniforms(), 4);
        assert_eq!(tracker.uniform_offset(2), Some(16));

        // Matrices
        assert_eq!(sksl_type_to_alignment_mask(SkSLType::Float2x2), Some(0x7));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Float2x2), Some(16));
        assert_eq!(sksl_type_to_alignment_mask(SkSLType::Float3x3), Some(0xF));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Float3x3), Some(48));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Float4x4), Some(64));
        assert_eq!(sksl_type_to_alignment_mask(SkSLType::Half2x2), Some(0x3));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Half2x2), Some(8));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Half3x3), Some(24));
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Half4x4), Some(32));
        assert_eq!(sksl_type_to_alignment_mask(SkSLType::Bool), None);
        assert_eq!(sksl_type_to_mtl_size(SkSLType::Texture2DSampler), None);

        // Samplers & prefixes
        assert_eq!(tracker.add_sampler(), 0);
        assert_eq!(tracker.add_sampler(), 1);
        assert_eq!(tracker.num_samplers(), 2);
        assert_eq!(uniform_name_prefix("uViewMatrix", "sk_"), 0);
        assert_eq!(uniform_name_prefix("sk_RTAdjust", "sk_"), 0);
        assert_eq!(uniform_name_prefix("color", "sk_"), b'u');
        assert_eq!(format_uniform_offset_qualifier(16), "offset=16");
        assert_eq!(format_sampler_binding_qualifier(2), "metal, binding=2");
        assert!(format_uniform_block_decl(0, "float4 x;").contains("binding=0"));
        assert!(format_uniform_block_decl(0, "").is_empty());
    }

    #[test]
    fn varying_handler_locations_and_limits() {
        let res = plan_varyings(&[SkSLType::Float4, SkSLType::Half2, SkSLType::Float]);
        assert!(res.valid);
        assert_eq!(res.location_count, 3);
        assert_eq!(res.component_count, 7);
        assert_eq!(res.locations, vec![0, 1, 2]);
        assert_eq!(format_varying_location_qualifier(2), "location = 2");

        // Matrix varying rejected
        let bad_type = plan_varyings(&[SkSLType::Float2, SkSLType::Float3x3]);
        assert!(!bad_type.valid);
        assert_eq!(bad_type.invalid_index, 1);

        // Exceeds 60 components (16 * 4 = 64 > 60)
        let too_many_components = plan_varyings(&[SkSLType::Float4; 16]);
        assert!(!too_many_components.valid);
        assert_eq!(too_many_components.component_count, 64);

        // Exceeds 32 locations
        let too_many_locs = plan_varyings(&[SkSLType::Float; 33]);
        assert!(!too_many_locs.valid);
        assert_eq!(too_many_locs.location_count, 33);
    }

    #[test]
    fn pipeline_data_manager_validation_and_upload_strategy() {
        assert!(validate_uniform_set(
            UniformSetKind::Float1v,
            SkSLType::Half,
            1,
            0
        ));
        assert!(!validate_uniform_set(
            UniformSetKind::Float1v,
            SkSLType::Half,
            2,
            0
        ));
        assert!(validate_uniform_set(
            UniformSetKind::Matrix2fv,
            SkSLType::Half2x2,
            3,
            4
        ));
        assert_eq!(UniformSetKind::Matrix2fv.scalar_count(3), 12);
        assert_eq!(UniformSetKind::Int2v.scalar_count(5), 10);

        let no_op = plan_uniform_upload(64, false, 4096, true);
        assert_eq!(no_op.mode, UniformUploadMode::None);
        assert!(!no_op.clear_dirty_flag);

        let push = plan_uniform_upload(256, true, 4096, true);
        assert_eq!(push.mode, UniformUploadMode::SetBytes);
        assert_eq!(push.binding_index, 0);
        assert!(push.clear_dirty_flag);

        let ring = plan_uniform_upload(8192, true, 4096, true);
        assert_eq!(ring.mode, UniformUploadMode::RingBuffer);
        assert_eq!(ring.size, 8192);

        let ring_old_os = plan_uniform_upload(64, true, 4096, false);
        assert_eq!(ring_old_os.mode, UniformUploadMode::RingBuffer);
    }

    #[test]
    fn pipeline_state_vertex_blend_scissor_rt_and_stencil() {
        // Vertex formats + macOS 10.13 gating
        assert_eq!(
            attribute_type_to_mtl_format(GrVertexAttribType::Float4, true),
            MtlVertexFormat::Float4
        );
        assert_eq!(
            attribute_type_to_mtl_format(GrVertexAttribType::Half, true),
            MtlVertexFormat::Half
        );
        assert_eq!(
            attribute_type_to_mtl_format(GrVertexAttribType::Half, false),
            MtlVertexFormat::Invalid
        );
        assert_eq!(
            attribute_type_to_mtl_format(GrVertexAttribType::UShort4Norm, false),
            MtlVertexFormat::UShort4Normalized
        );

        // Vertex/instance bindings
        let b_both = plan_vertex_bindings(true, true);
        assert_eq!(b_both.vertex_binding, 1);
        assert_eq!(b_both.instance_binding, 2);
        let b_inst_only = plan_vertex_bindings(false, true);
        assert_eq!(b_inst_only.vertex_binding, 0);
        assert_eq!(b_inst_only.instance_binding, 1);

        // Blend & color attachment
        let disabled = plan_color_attachment(
            pf::RGBA8_UNORM,
            GrBlendEquation::Add,
            GrBlendCoeff::One,
            GrBlendCoeff::Zero,
            true,
            true,
        );
        assert!(!disabled.blending_enabled);
        assert!(disabled.writes_color);

        let dual_src = plan_color_attachment(
            pf::BGRA8_UNORM,
            GrBlendEquation::Subtract,
            GrBlendCoeff::S2C,
            GrBlendCoeff::IS2A,
            false,
            true,
        );
        assert!(dual_src.blending_enabled);
        assert_eq!(dual_src.source_rgb_blend_factor, MtlBlendFactor::Source1Color);
        assert_eq!(
            dual_src.destination_alpha_blend_factor,
            MtlBlendFactor::OneMinusSource1Alpha
        );
        assert_eq!(dual_src.rgb_blend_operation, MtlBlendOperation::Subtract);
        assert!(!dual_src.writes_color);

        assert_eq!(
            blend_coeff_to_mtl(GrBlendCoeff::S2C, false),
            MtlBlendFactor::Zero
        );
        assert!(should_set_blend_constants(
            GrBlendCoeff::ConstC,
            GrBlendCoeff::Zero
        ));
        assert!(!should_set_blend_constants(
            GrBlendCoeff::SA,
            GrBlendCoeff::ISA
        ));

        // Scissor clamping & bottom-left Y-flip
        let sc_tl = compute_dynamic_scissor_rect(100, 80, true, -10, 10, 50, 90);
        assert_eq!(
            sc_tl,
            ScissorRectPlan {
                x: 0,
                y: 10,
                width: 50,
                height: 70
            }
        );
        let sc_bl = compute_dynamic_scissor_rect(100, 80, false, 10, 10, 50, 30);
        assert_eq!(
            sc_bl,
            ScissorRectPlan {
                x: 10,
                y: 50, // 80 - 30
                width: 40,
                height: 20
            }
        );
        let sc_empty = compute_dynamic_scissor_rect(100, 80, true, 120, 10, 140, 20);
        assert_eq!(sc_empty.width, 0);
        assert_eq!(sc_empty.height, 0);

        // RT state update
        let rt_same = plan_rt_state_update(100, 200, 0, 100, 200, 0);
        assert!(!rt_same.needs_update);
        let rt_tl = plan_rt_state_update(-1, -1, -1, 100, 200, 0);
        assert!(rt_tl.needs_update);
        assert!(rt_tl.flip_rt_adjust);
        assert!(!rt_tl.flip_rt_flip);
        assert_eq!(rt_tl.rt_flip, [0.0, 1.0]);
        let rt_bl = plan_rt_state_update(100, 200, 0, 100, 200, 1);
        assert!(rt_bl.needs_update);
        assert!(!rt_bl.flip_rt_adjust);
        assert!(rt_bl.flip_rt_flip);
        assert_eq!(rt_bl.rt_flip, [200.0, -1.0]);

        // Stencil reference & sampling checks
        let st_two = plan_stencil_reference(false, true, true, 0, 1, 2);
        assert_eq!(st_two.action, StencilRefAction::TwoSided);
        assert_eq!((st_two.front_ref, st_two.back_ref), (1, 2));
        assert!(doesnt_sample_attachment(10, 20, &[1, 2, 3]));
        assert!(!doesnt_sample_attachment(10, 20, &[1, 20, 3]));

        // Shader cache tags & debug label split
        assert_eq!(classify_shader_cache_tag(FOURCC_MSL), ShaderCacheTag::Msl);
        assert_eq!(classify_shader_cache_tag(FOURCC_SKSL), ShaderCacheTag::Sksl);
        assert_eq!(classify_shader_cache_tag(0x1234), ShaderCacheTag::Unknown);
        assert_eq!(debug_label_prefix_len("Line1\nLine2"), 5);
        assert_eq!(debug_label_prefix_len("SingleLine"), 10);
    }

    #[test]
    fn ops_render_pass_setup_resolve_bounds_and_draws() {
        assert_eq!(
            gr_to_mtl_primitive(GrPrimitiveType::Triangles),
            MtlPrimitiveType::Triangle
        );
        assert_eq!(
            gr_to_mtl_primitive(GrPrimitiveType::LineStrip),
            MtlPrimitiveType::LineStrip
        );

        let clear_setup = plan_ops_render_pass_setup(
            GrLoadOp::Clear,
            GrStoreOp::Store,
            GrLoadOp::Discard,
            GrStoreOp::Discard,
        );
        assert_eq!(clear_setup.color_load_action, MtlLoadAction::Clear);
        assert_eq!(clear_setup.stencil_load_action, MtlLoadAction::DontCare);
        assert!(clear_setup.eager_clear_encoder);
        assert!(clear_setup.initial_bounds_full);

        let load_setup = plan_ops_render_pass_setup(
            GrLoadOp::Load,
            GrStoreOp::Store,
            GrLoadOp::Load,
            GrStoreOp::Store,
        );
        assert!(!load_setup.eager_clear_encoder);

        let resolve = plan_resolve_setup(true, MtlLoadAction::Load, 64, 48, false);
        assert!(resolve.needs_load_msaa_from_resolve);
        assert_eq!(resolve.store_action, MtlStoreAction::MultisampleResolve);
        assert_eq!(resolve.native_bounds, IRect::make_wh(64, 48));

        let pbounds = compute_pipeline_bounds(
            100,
            100,
            true,
            IRect {
                left: 20,
                top: 30,
                right: 120,
                bottom: 80,
            },
        );
        assert_eq!(
            pbounds,
            IRect {
                left: 20,
                top: 30,
                right: 100,
                bottom: 80
            }
        );
        assert_eq!(clear_stencil_value(8, true), 128);
        assert_eq!(clear_stencil_value(8, false), 0);
        assert_eq!(vertex_buffer_binding_index(0), Some(1));
        assert_eq!(vertex_buffer_binding_index(2), Some(3));
        assert_eq!(vertex_buffer_binding_index(3), None);

        let indexed = compute_draw_indexed_offsets(24, 10, 5);
        assert_eq!(indexed.vertex_offset, 240);
        assert_eq!(indexed.index_offset, 10);
        assert_eq!(compute_draw_indexed_instanced_offset(7), 14);
        assert_eq!(triangle_fill_mode(false, true), MtlTriangleFillMode::Lines);
        assert_eq!(triangle_fill_mode(false, false), MtlTriangleFillMode::Fill);
        let vp = viewport_from_dimensions(640, 480);
        assert_eq!(vp.width, 640.0);
        assert_eq!(vp.zfar, 1.0);
    }

    #[test]
    fn render_target_and_resource_provider_caches() {
        assert_eq!(renderpass_features_to_index(false, false), 0);
        assert_eq!(renderpass_features_to_index(true, false), 1);
        assert_eq!(renderpass_features_to_index(false, true), 2);
        assert_eq!(renderpass_features_to_index(true, true), 3);

        let rt_msaa = plan_wrapped_render_target(4, 1, true);
        assert_eq!(
            rt_msaa.mode,
            WrappedRenderTargetMode::AllocateMsaaWithManualResolve
        );
        assert!(rt_msaa.requires_manual_msaa_resolve);
        let rt_bad = plan_wrapped_render_target(4, 1, false);
        assert_eq!(rt_bad.mode, WrappedRenderTargetMode::Invalid);
        let (c_lbl, r_lbl) = format_render_target_labels("Surface", true);
        assert_eq!(c_lbl, "_Skia_MSAA_Surface");
        assert_eq!(r_lbl.as_deref(), Some("_Skia_Resolve_Surface"));

        // MSAA load shader & cache
        assert!(MSAA_LOAD_MSL_SOURCE.contains("vertexMain"));
        assert!(MSAA_LOAD_MSL_SOURCE.contains("fragmentMain"));
        let mut msaa_cache = MsaaLoadPipelineCache::new();
        let k = MsaaLoadPipelineKey {
            color_format: pf::RGBA8_UNORM,
            sample_count: 4,
            stencil_format: pf::STENCIL8,
        };
        assert_eq!(msaa_cache.find(k), None);
        assert_eq!(msaa_cache.insert(k), 0);
        assert_eq!(msaa_cache.find(k), Some(0));

        // PipelineStateCache LRU + precompile promotion
        let mut cache = PipelineStateCacheTracker::new(2);
        let k1 = vec![1, 2, 3];
        let k2 = vec![4, 5, 6];
        let k3 = vec![7, 8, 9];

        assert_eq!(cache.lookup(&k1), PipelineCacheLookupAction::CompileMiss);
        assert_eq!(cache.record_miss_result(k1.clone(), true, true), None);
        assert_eq!(cache.lookup(&k1), PipelineCacheLookupAction::Hit);
        cache.record_hit(true);

        // Insert precompiled k2, then promote it
        assert_eq!(cache.insert_precompiled(k2.clone()), None);
        assert_eq!(
            cache.lookup(&k2),
            PipelineCacheLookupAction::PromotePrecompiled
        );
        assert_eq!(
            cache.record_promote_result(&k2, true, false),
            ProgramCacheResult::Partial
        );
        assert_eq!(cache.lookup(&k2), PipelineCacheLookupAction::Hit);

        // Touch k1 so k2 is LRU, then insert k3 -> evicts k2
        assert_eq!(cache.lookup(&k1), PipelineCacheLookupAction::Hit);
        assert_eq!(cache.record_miss_result(k3.clone(), true, false), Some(k2));
        assert_eq!(cache.count(), 2);
        assert_eq!(cache.stats().evictions, 1);
        assert_eq!(cache.stats().compilation_successes, 2);
        assert_eq!(cache.stats().partial_compilation_successes, 1);
        cache.reset();
        assert_eq!(cache.count(), 0);
    }

    #[test]
    fn gpu_exec_upload_clear_backend_transfer_copy_and_surface() {
        assert!(check_max_blit_width(32767));
        assert!(!check_max_blit_width(32768));
        assert_eq!(
            mtl_format_to_backend_tex_clear_colortype(pf::BGRA8_UNORM),
            GrColorType::Bgra8888
        );
        assert_eq!(
            mtl_format_to_backend_tex_clear_colortype(pf::ETC2_RGB8),
            GrColorType::Unknown
        );

        // Upload 3 mips (8x8, 4x4, 2x2) with bpp=4
        let up = plan_upload_to_texture(8, 8, 4, 4, 4, &[true, true, true]);
        assert!(up.valid);
        assert!(!up.no_op);
        assert!(up.mark_mipmaps_dirty);
        assert_eq!(up.mips.len(), 3);
        assert_eq!(up.mips[0].offset, 0);
        assert_eq!(up.mips[1].offset, 256);
        assert_eq!(up.mips[2].offset, 256 + 64);
        assert_eq!(up.combined_buffer_size, 256 + 64 + 16);

        // Upload with gap -> invalid
        let bad_up = plan_upload_to_texture(8, 8, 4, 4, 2, &[true, false]);
        assert!(!bad_up.valid);

        // Clear texture levels 0 and 1
        let clr = plan_clear_texture(8, 8, 3, 2, 0b11, 4);
        assert!(clr.valid);
        assert_eq!(clr.mips.len(), 2);
        assert_eq!(clr.mips[0].offset, 0);
        assert_eq!(clr.mips[1].offset, 128);
        assert_eq!(clr.combined_buffer_size, 128 + 32);

        // Backend texture descriptor
        let bd = plan_backend_texture_descriptor(
            pf::RGBA8_UNORM,
            64,
            32,
            4,
            true,
            true,
            true,
            true,
            true,
        );
        assert!(bd.valid);
        assert_eq!(bd.mipmap_level_count, 7);
        assert_eq!(
            bd.usage,
            mtl_texture_usage::SHADER_READ | mtl_texture_usage::RENDER_TARGET
        );
        assert_eq!(bd.storage_mode, MtlStorageMode::Private as u32);
        assert_eq!(bd.texture_type, MtlTextureType::Type2DMultisample as u32);

        // Transfer validation
        let xfer_ok = plan_transfer_pixels_to(16, 16, 5, 5, 4, 4, 8, 64);
        assert!(xfer_ok.valid);
        assert_eq!(xfer_ok.image_bytes, 1024);
        let xfer_unaligned = plan_transfer_pixels_to(16, 16, 5, 5, 4, 4, 2, 64);
        assert!(!xfer_unaligned.valid);

        // Copy surface strategy
        assert_eq!(
            select_copy_surface_strategy(16, 16, 16, 16, true, true, true, false),
            CopySurfaceStrategy::Resolve
        );
        assert_eq!(
            select_copy_surface_strategy(16, 16, 16, 16, false, true, false, true),
            CopySurfaceStrategy::Unsupported
        );
        assert_eq!(
            select_copy_surface_strategy(16, 16, 16, 16, false, false, false, true),
            CopySurfaceStrategy::Blit
        );

        // Load MSAA from resolve NDC transform (full rect -> scale 2, offset -1)
        let u = compute_load_msaa_from_resolve_uniforms(0, 0, 100, 50, 100, 50);
        assert_eq!(u.pos_xform, [2.0, 2.0, -1.0, -1.0]);
        assert_eq!(u.texture_size, [100, 50]);

        // Submit plan
        let idle_sync = plan_submit_command_buffer(true, false, true);
        assert!(!idle_sync.commit_current);
        assert!(idle_sync.wait_for_outstanding_on_idle);
        assert!(idle_sync.call_current_finished_callbacks_on_idle);

        let active_async = plan_submit_command_buffer(true, true, false);
        assert!(active_async.commit_current);
        assert!(!active_async.wait_until_completed);

        assert!(can_regenerate_mipmaps(false, pf::RGBA8_UNORM));
        assert!(!can_regenerate_mipmaps(false, pf::R8_UNORM));
        assert_eq!(device_location_to_cstr_bytes(0), b"builtIn\0");
        assert_eq!(read_write_texture_tier_to_cstr_bytes(2), b"tier2\0");
        assert_eq!(argument_buffers_tier_to_cstr_bytes(1), b"tier2\0");

        // Surface wrap planning
        let surf_fb = plan_wrap_metal_surface(1280.0, 720.0, 4, true);
        assert_eq!((surf_fb.width, surf_fb.height), (1280, 720));
        assert!(surf_fb.requires_manual_msaa_resolve);
        assert!(surf_fb.wrap_as_render_target_only);
        assert!(!surf_fb.pass_texture_info);
    }

    #[test]
    fn exhaustive_vertex_attrib_and_blend_coeff_mappings() {
        // Every GrVertexAttribType 0..26 maps to a valid format on macOS 10.13+
        for raw in 0..GR_VERTEX_ATTRIB_TYPE_COUNT as u32 {
            let ty = GrVertexAttribType::from_u32(raw).unwrap();
            let fmt = attribute_type_to_mtl_format(ty, true);
            assert_ne!(fmt, MtlVertexFormat::Invalid, "attrib {raw} should be valid on 10.13+");
        }
        assert_eq!(GrVertexAttribType::from_u32(26), None);

        // Pre-10.13 gates the 5 scalar/sub-word formats to Invalid
        for gated in [
            GrVertexAttribType::Half,
            GrVertexAttribType::Byte,
            GrVertexAttribType::UByte,
            GrVertexAttribType::UByteNorm,
            GrVertexAttribType::UShortNorm,
        ] {
            assert_eq!(
                attribute_type_to_mtl_format(gated, false),
                MtlVertexFormat::Invalid
            );
        }

        // Every GrBlendCoeff 0..17 maps cleanly with and without 10.12 dual-source blending
        for raw in 0..=16u8 {
            let c = GrBlendCoeff::from_u8(raw).unwrap();
            let _ = blend_coeff_to_mtl(c, true);
            let _ = blend_coeff_to_mtl(c, false);
        }
        assert_eq!(GrBlendCoeff::from_u8(17), None);
        assert_eq!(
            blend_equation_to_mtl(GrBlendEquation::Add),
            Some(MtlBlendOperation::Add)
        );
        assert_eq!(
            blend_equation_to_mtl(GrBlendEquation::Subtract),
            Some(MtlBlendOperation::Subtract)
        );
        assert_eq!(
            blend_equation_to_mtl(GrBlendEquation::ReverseSubtract),
            Some(MtlBlendOperation::ReverseSubtract)
        );
        assert_eq!(blend_equation_to_mtl(GrBlendEquation::FirstAdvanced), None);
    }

    #[test]
    fn exhaustive_sksl_types_and_clear_colortypes() {
        // Round-trip all 41 SkSLType discriminants
        for raw in 0..SKSL_TYPE_COUNT as u8 {
            let ty = SkSLType::from_u8(raw).unwrap();
            assert_eq!(ty as u8, raw);
            if ty.can_be_uniform_value() {
                assert!(sksl_type_to_alignment_mask(ty).is_some());
                assert!(sksl_type_to_mtl_size(ty).is_some());
            }
        }
        assert_eq!(SkSLType::from_u8(SKSL_TYPE_COUNT as u8), None);

        // All 16 clearable Metal pixel formats map to non-Unknown GrColorType
        let clearable = [
            (pf::A8_UNORM, GrColorType::Alpha8),
            (pf::R8_UNORM, GrColorType::R8),
            (pf::B5G6R5_UNORM, GrColorType::Bgr565),
            (pf::ABGR4_UNORM, GrColorType::Abgr4444),
            (pf::RGBA8_UNORM, GrColorType::Rgba8888),
            (pf::RGBA8_UNORM_SRGB, GrColorType::Rgba8888Srgb),
            (pf::RG8_UNORM, GrColorType::Rg88),
            (pf::BGRA8_UNORM, GrColorType::Bgra8888),
            (pf::RGB10A2_UNORM, GrColorType::Rgba1010102),
            (pf::BGR10A2_UNORM, GrColorType::Bgra1010102),
            (pf::R16_FLOAT, GrColorType::RF16),
            (pf::RGBA16_FLOAT, GrColorType::RgbaF16),
            (pf::R16_UNORM, GrColorType::R16),
            (pf::RG16_UNORM, GrColorType::Rg1616),
            (pf::RGBA16_UNORM, GrColorType::Rgba16161616),
            (pf::RG16_FLOAT, GrColorType::RgF16),
        ];
        for (fmt, expected_ct) in clearable {
            assert_eq!(mtl_format_to_backend_tex_clear_colortype(fmt), expected_ct);
        }
    }

    #[test]
    fn upload_bpp3_non_pow2_alignment_and_gpu_make_validation() {
        // bpp=3 uses desired_alignment = 12 (non-pow2!)
        let up = plan_upload_to_texture(5, 4, 3, 4, 1, &[true]);
        assert!(up.valid);
        assert_eq!(up.desired_alignment, 12);
        assert_eq!(up.staging_alignment, 4);
        assert_eq!(up.mips[0].trim_row_bytes, 15);
        assert_eq!(up.mips[0].aligned_row_bytes, 24); // ceil(15/12)*12 = 24
        assert_eq!(up.combined_buffer_size, 96);
        assert!(!up.mark_mipmaps_dirty);

        // Single level null pixels -> no-op success
        let noop = plan_upload_to_texture(8, 8, 4, 1, 1, &[false]);
        assert!(noop.valid);
        assert!(noop.no_op);

        // Clear with mask == 0 -> no-op success
        let clr_noop = plan_clear_texture(8, 8, 2, 4, 0, 4);
        assert!(clr_noop.valid);
        assert!(clr_noop.no_op);

        // GPU make validation
        assert_eq!(
            validate_gpu_make(true, true, true),
            GpuMakeValidation::Ok
        );
        assert_eq!(
            validate_gpu_make(false, true, true),
            GpuMakeValidation::MissingDeviceOrQueue
        );
        assert_eq!(
            validate_gpu_make(true, true, false),
            GpuMakeValidation::UnsupportedOsVersion
        );

        // Surface wrap non-framebufferOnly 1x
        let surf_tex = plan_wrap_metal_surface(800.0, 600.0, 1, false);
        assert!(!surf_tex.requires_manual_msaa_resolve);
        assert!(!surf_tex.wrap_as_render_target_only);
        assert!(surf_tex.pass_texture_info);

        // JSON enum string edge cases
        assert_eq!(device_location_to_cstr_bytes(u32::MAX), b"unspecified\0");
        assert_eq!(device_location_to_cstr_bytes(99), b"unknown\0");
        assert_eq!(read_write_texture_tier_to_cstr_bytes(0), b"tierNone\0");
        assert_eq!(argument_buffers_tier_to_cstr_bytes(99), b"unknown\0");
    }
}
