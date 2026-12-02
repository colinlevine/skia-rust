//! Safe Rust port of `DawnGraphicsPipeline.cpp` and `DawnComputePipeline.cpp`.

use skia_rs_graphite_core::texture_format::{
    texture_format_has_depth, texture_format_has_stencil, TextureFormat,
};

use crate::formats::texture_format_to_dawn_format;
use crate::wgpu_constants::{
    compute_resource_type, load_op, pipeline_bindings, pipeline_creation_flags, primitive_type,
    wgpu_blend_factor, wgpu_blend_operation, wgpu_buffer_binding_type, wgpu_color_write_mask,
    wgpu_compare_function, wgpu_cull_mode, wgpu_front_face, wgpu_index_format,
    wgpu_primitive_topology, wgpu_sampler_binding_type, wgpu_shader_stage,
    wgpu_stencil_operation, wgpu_storage_texture_access, wgpu_texture_format,
    wgpu_texture_sample_type, wgpu_texture_view_dimension, wgpu_vertex_format,
    wgpu_vertex_step_mode,
};

// ============================================================================
// DawnGraphicsPipeline helpers (`DawnGraphicsPipeline.cpp`)
// ============================================================================

/// Exact port of `attribute_type_to_dawn(VertexAttribType)`.
pub const fn attribute_type_to_dawn(attrib_type: u8) -> u32 {
    match attrib_type {
        0 => wgpu_vertex_format::FLOAT32,    // kFloat
        1 => wgpu_vertex_format::FLOAT32X2,  // kFloat2
        2 => wgpu_vertex_format::FLOAT32X3,  // kFloat3
        3 => wgpu_vertex_format::FLOAT32X4,  // kFloat4
        // 4 = kHalf (unsupported)
        5 => wgpu_vertex_format::FLOAT16X2,  // kHalf2
        6 => wgpu_vertex_format::FLOAT16X4,  // kHalf4
        7 => wgpu_vertex_format::SINT32X2,   // kInt2
        8 => wgpu_vertex_format::SINT32X3,   // kInt3
        9 => wgpu_vertex_format::SINT32X4,   // kInt4
        10 => wgpu_vertex_format::UINT32X2,  // kUInt2
        // 11 = kByte (unsupported)
        12 => wgpu_vertex_format::SINT8X2,   // kByte2
        13 => wgpu_vertex_format::SINT8X4,   // kByte4
        // 14 = kUByte (unsupported)
        15 => wgpu_vertex_format::UINT8X2,   // kUByte2
        16 => wgpu_vertex_format::UINT8X4,   // kUByte4
        // 17 = kUByte_norm (unsupported)
        18 => wgpu_vertex_format::UNORM8X4,  // kUByte4_norm
        19 => wgpu_vertex_format::SINT16X2,  // kShort2
        20 => wgpu_vertex_format::SINT16X4,  // kShort4
        21 => wgpu_vertex_format::UINT16X2,  // kUShort2
        22 => wgpu_vertex_format::UNORM16X2, // kUShort2_norm
        23 => wgpu_vertex_format::SINT32,    // kInt
        24 => wgpu_vertex_format::UINT32,    // kUInt
        // 25 = kUShort_norm (unsupported)
        26 => wgpu_vertex_format::UNORM16X4, // kUShort4_norm
        _ => 0,
    }
}

/// Exact port of `compare_op_to_dawn(CompareOp)`.
pub const fn compare_op_to_dawn(op: u8) -> u32 {
    match op {
        0 => wgpu_compare_function::ALWAYS,        // kAlways
        1 => wgpu_compare_function::NEVER,         // kNever
        2 => wgpu_compare_function::GREATER,       // kGreater
        3 => wgpu_compare_function::GREATER_EQUAL, // kGEqual
        4 => wgpu_compare_function::LESS,          // kLess
        5 => wgpu_compare_function::LESS_EQUAL,    // kLEqual
        6 => wgpu_compare_function::EQUAL,         // kEqual
        7 => wgpu_compare_function::NOT_EQUAL,     // kNotEqual
        _ => wgpu_compare_function::UNDEFINED,
    }
}

/// Exact port of `stencil_op_to_dawn(StencilOp)`.
pub const fn stencil_op_to_dawn(op: u8) -> u32 {
    match op {
        0 => wgpu_stencil_operation::KEEP,            // kKeep
        1 => wgpu_stencil_operation::ZERO,            // kZero
        2 => wgpu_stencil_operation::REPLACE,         // kReplace
        3 => wgpu_stencil_operation::INVERT,          // kInvert
        4 => wgpu_stencil_operation::INCREMENT_WRAP,  // kIncWrap
        5 => wgpu_stencil_operation::DECREMENT_WRAP,  // kDecWrap
        6 => wgpu_stencil_operation::INCREMENT_CLAMP, // kIncClamp
        7 => wgpu_stencil_operation::DECREMENT_CLAMP, // kDecClamp
        _ => wgpu_stencil_operation::UNDEFINED,
    }
}

/// Plain-data equivalent of `wgpu::StencilFaceState`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnStencilFacePlan {
    pub compare: u32,
    pub fail_op: u32,
    pub depth_fail_op: u32,
    pub pass_op: u32,
}

/// Exact port of `stencil_face_to_dawn(StencilSettings::Face)`.
pub const fn stencil_face_to_dawn(
    compare_op: u8,
    fail_op: u8,
    depth_fail_op: u8,
    pass_op: u8,
) -> DawnStencilFacePlan {
    DawnStencilFacePlan {
        compare: compare_op_to_dawn(compare_op),
        fail_op: stencil_op_to_dawn(fail_op),
        depth_fail_op: stencil_op_to_dawn(depth_fail_op),
        pass_op: stencil_op_to_dawn(pass_op),
    }
}

/// Plain-data equivalent of `wgpu::VertexAttribute`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnVertexAttributePlan {
    pub format: u32,
    pub offset: u64,
    pub shader_location: u32,
}

/// Exact port of `create_vertex_attributes`.
pub fn build_vertex_attributes(
    cpu_types: &[u8],
    align4_sizes: &[u32],
    shader_location_offset: u32,
    out: &mut Vec<DawnVertexAttributePlan>,
) -> u64 {
    let n = cpu_types.len().min(align4_sizes.len());
    out.clear();
    out.reserve(n);
    let mut offset: u64 = 0;
    for i in 0..n {
        out.push(DawnVertexAttributePlan {
            format: attribute_type_to_dawn(cpu_types[i]),
            offset,
            shader_location: shader_location_offset + (i as u32),
        });
        offset += align4_sizes[i] as u64;
    }
    offset
}

/// Exact port of `blend_coeff_to_dawn_blend`.
pub const fn blend_coeff_to_dawn_blend(dual_source_blending: bool, coeff: u8) -> u32 {
    match coeff {
        0 => wgpu_blend_factor::ZERO,                // kZero
        1 => wgpu_blend_factor::ONE,                 // kOne
        2 => wgpu_blend_factor::SRC,                 // kSC
        3 => wgpu_blend_factor::ONE_MINUS_SRC,       // kISC
        4 => wgpu_blend_factor::DST,                 // kDC
        5 => wgpu_blend_factor::ONE_MINUS_DST,       // kIDC
        6 => wgpu_blend_factor::SRC_ALPHA,           // kSA
        7 => wgpu_blend_factor::ONE_MINUS_SRC_ALPHA, // kISA
        8 => wgpu_blend_factor::DST_ALPHA,           // kDA
        9 => wgpu_blend_factor::ONE_MINUS_DST_ALPHA, // kIDA
        10 => wgpu_blend_factor::CONSTANT,           // kConstC
        11 => wgpu_blend_factor::ONE_MINUS_CONSTANT, // kIConstC
        12 => {
            if dual_source_blending {
                wgpu_blend_factor::SRC1
            } else {
                wgpu_blend_factor::ZERO
            }
        }
        13 => {
            if dual_source_blending {
                wgpu_blend_factor::ONE_MINUS_SRC1
            } else {
                wgpu_blend_factor::ZERO
            }
        }
        14 => {
            if dual_source_blending {
                wgpu_blend_factor::SRC1_ALPHA
            } else {
                wgpu_blend_factor::ZERO
            }
        }
        15 => {
            if dual_source_blending {
                wgpu_blend_factor::ONE_MINUS_SRC1_ALPHA
            } else {
                wgpu_blend_factor::ZERO
            }
        }
        _ => wgpu_blend_factor::ZERO, // kIllegal
    }
}

/// Exact port of `blend_coeff_to_dawn_blend_for_alpha`.
pub const fn blend_coeff_to_dawn_blend_for_alpha(dual_source_blending: bool, coeff: u8) -> u32 {
    match coeff {
        2 => wgpu_blend_factor::SRC_ALPHA,           // kSC -> SrcAlpha
        3 => wgpu_blend_factor::ONE_MINUS_SRC_ALPHA, // kISC -> OneMinusSrcAlpha
        4 => wgpu_blend_factor::DST_ALPHA,           // kDC -> DstAlpha
        5 => wgpu_blend_factor::ONE_MINUS_DST_ALPHA, // kIDC -> OneMinusDstAlpha
        _ => blend_coeff_to_dawn_blend(dual_source_blending, coeff),
    }
}

/// Exact port of `blend_equation_to_dawn_blend_op`.
pub const fn blend_equation_to_dawn_blend_op(equation: u8) -> u32 {
    match equation {
        0 => wgpu_blend_operation::ADD,
        1 => wgpu_blend_operation::SUBTRACT,
        2 => wgpu_blend_operation::REVERSE_SUBTRACT,
        _ => wgpu_blend_operation::ADD,
    }
}

/// Exact port of `skgpu::BlendShouldDisable`.
#[inline]
pub const fn blend_should_disable(equation: u8, src_coeff: u8, dst_coeff: u8) -> bool {
    // BlendEquation::kAdd == 0, BlendCoeff::kOne == 1, BlendCoeff::kZero == 0
    equation == 0 && src_coeff == 1 && dst_coeff == 0
}

/// Input to `plan_graphics_pipeline`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct DawnGraphicsPipelineInput {
    pub has_fragment_sksl: u8,
    pub dual_source_blending: u8,
    pub blend_equation: u8,
    pub blend_src_coeff: u8,
    pub blend_dst_coeff: u8,
    pub blend_writes_color: u8,

    pub color_format: u8,
    pub resolve_format: u8,
    pub resolve_load_op: u8,
    pub load_op_affects_msaa_pipelines: u8,

    pub ds_format: u8,
    pub depth_enabled: u8,
    pub depth_write_enabled: u8,
    pub depth_compare_op: u8,

    pub stencil_enabled: u8,
    pub stencil_front_compare: u8,
    pub stencil_front_fail: u8,
    pub stencil_front_depth_fail: u8,
    pub stencil_front_pass: u8,
    pub stencil_back_compare: u8,
    pub stencil_back_fail: u8,
    pub stencil_back_depth_fail: u8,
    pub stencil_back_pass: u8,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,

    pub vs_uses_storage: u8,
    pub fs_uses_storage: u8,
    pub num_textures_and_samplers: i32,
    pub first_sampler_is_immutable: u8,
    pub use_push_constants: u8,

    pub static_stride: u64,
    pub append_stride: u64,
    pub appends_vertices: u8,

    pub primitive_type: u8,
    pub sample_count: u8,
    pub caps_use_async_pipeline_creation: u8,
    pub pipeline_creation_flags: u8,
}

/// Complete planned `wgpu::RenderPipelineDescriptor` state produced by `plan_graphics_pipeline`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnGraphicsPipelinePlan {
    pub blend_on: u8,
    pub blend_color_op: u32,
    pub blend_color_src: u32,
    pub blend_color_dst: u32,
    pub blend_alpha_op: u32,
    pub blend_alpha_src: u32,
    pub blend_alpha_dst: u32,

    pub color_format: u32,
    pub color_write_mask: u64,
    pub expand_resolve_texture: u8,

    pub has_depth_stencil: u8,
    pub ds_format: u32,
    pub depth_write_enabled: u8,
    pub depth_compare: u32,
    pub has_stencil: u8,
    pub stencil_front: DawnStencilFacePlan,
    pub stencil_back: DawnStencilFacePlan,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,

    pub storage_visibility: u64,
    pub has_fragment_samplers: u8,
    pub use_single_texture_sampler_layout: u8,
    pub bind_group_layout_count: u32,
    pub immediate_size: u32,

    pub static_step_mode: u32,
    pub append_step_mode: u32,

    pub front_face: u32,
    pub cull_mode: u32,
    pub topology: u32,
    pub strip_index_format: u32,

    pub multisample_count: u32,
    pub multisample_mask: u32,

    pub for_precompilation: u8,
    pub use_async: u8,
}

/// Exact port of `DawnGraphicsPipeline::Make` descriptor planning logic.
pub fn plan_graphics_pipeline(inp: &DawnGraphicsPipelineInput) -> DawnGraphicsPipelinePlan {
    let has_fs = inp.has_fragment_sksl != 0;
    let dsb = inp.dual_source_blending != 0;
    let blend_on = !blend_should_disable(inp.blend_equation, inp.blend_src_coeff, inp.blend_dst_coeff);

    let (blend_color_op, blend_color_src, blend_color_dst, blend_alpha_op, blend_alpha_src, blend_alpha_dst) =
        if blend_on {
            (
                blend_equation_to_dawn_blend_op(inp.blend_equation),
                blend_coeff_to_dawn_blend(dsb, inp.blend_src_coeff),
                blend_coeff_to_dawn_blend(dsb, inp.blend_dst_coeff),
                blend_equation_to_dawn_blend_op(inp.blend_equation),
                blend_coeff_to_dawn_blend_for_alpha(dsb, inp.blend_src_coeff),
                blend_coeff_to_dawn_blend_for_alpha(dsb, inp.blend_dst_coeff),
            )
        } else {
            (0, 0, 0, 0, 0, 0)
        };

    let color_tf = TextureFormat::from_u8(inp.color_format).unwrap_or(TextureFormat::Unsupported);
    let color_format = texture_format_to_dawn_format(color_tf);
    let color_write_mask = if inp.blend_writes_color != 0 && has_fs {
        wgpu_color_write_mask::ALL
    } else {
        wgpu_color_write_mask::NONE
    };

    let load_msaa_from_resolve = inp.resolve_format != (TextureFormat::Unsupported as u8)
        && inp.resolve_load_op == load_op::LOAD;
    let expand_resolve_texture =
        load_msaa_from_resolve && inp.load_op_affects_msaa_pipelines != 0;

    let ds_tf = TextureFormat::from_u8(inp.ds_format).unwrap_or(TextureFormat::Unsupported);
    let has_ds = ds_tf != TextureFormat::Unsupported;
    let ds_format = if has_ds {
        texture_format_to_dawn_format(ds_tf)
    } else {
        wgpu_texture_format::UNDEFINED
    };

    let depth_on = has_ds && inp.depth_enabled != 0 && texture_format_has_depth(ds_tf);
    let depth_write_enabled = if depth_on { inp.depth_write_enabled } else { 0 };
    let depth_compare = if depth_on {
        compare_op_to_dawn(inp.depth_compare_op)
    } else {
        wgpu_compare_function::UNDEFINED
    };

    let stencil_on = has_ds && inp.stencil_enabled != 0 && texture_format_has_stencil(ds_tf);
    let stencil_front = if stencil_on {
        stencil_face_to_dawn(
            inp.stencil_front_compare,
            inp.stencil_front_fail,
            inp.stencil_front_depth_fail,
            inp.stencil_front_pass,
        )
    } else {
        DawnStencilFacePlan::default()
    };
    let stencil_back = if stencil_on {
        stencil_face_to_dawn(
            inp.stencil_back_compare,
            inp.stencil_back_fail,
            inp.stencil_back_depth_fail,
            inp.stencil_back_pass,
        )
    } else {
        DawnStencilFacePlan::default()
    };

    let mut storage_visibility = wgpu_shader_stage::NONE;
    if inp.vs_uses_storage != 0 {
        storage_visibility |= wgpu_shader_stage::VERTEX;
    }
    if inp.fs_uses_storage != 0 {
        storage_visibility |= wgpu_shader_stage::FRAGMENT;
    }

    let has_fragment_samplers = has_fs && inp.num_textures_and_samplers > 0;
    let use_single_texture_sampler_layout = has_fragment_samplers
        && inp.num_textures_and_samplers == 2
        && inp.first_sampler_is_immutable == 0;

    let bind_group_layout_count = if has_fragment_samplers {
        pipeline_bindings::BIND_GROUP_COUNT as u32
    } else {
        (pipeline_bindings::BIND_GROUP_COUNT - 1) as u32
    };

    let immediate_size = if inp.use_push_constants != 0 {
        pipeline_bindings::INTRINSIC_UNIFORM_SIZE
    } else {
        0
    };

    let static_step_mode = if inp.static_stride != 0 {
        wgpu_vertex_step_mode::VERTEX
    } else {
        wgpu_vertex_step_mode::UNDEFINED
    };

    let append_step_mode = if inp.append_stride != 0 {
        if inp.appends_vertices != 0 {
            wgpu_vertex_step_mode::VERTEX
        } else {
            wgpu_vertex_step_mode::INSTANCE
        }
    } else {
        wgpu_vertex_step_mode::UNDEFINED
    };

    let (topology, strip_index_format) = match inp.primitive_type {
        primitive_type::TRIANGLES => (
            wgpu_primitive_topology::TRIANGLE_LIST,
            wgpu_index_format::UNDEFINED,
        ),
        primitive_type::TRIANGLE_STRIP => (
            wgpu_primitive_topology::TRIANGLE_STRIP,
            wgpu_index_format::UINT16,
        ),
        primitive_type::POINTS => (
            wgpu_primitive_topology::POINT_LIST,
            wgpu_index_format::UNDEFINED,
        ),
        _ => (
            wgpu_primitive_topology::TRIANGLE_LIST,
            wgpu_index_format::UNDEFINED,
        ),
    };

    let for_precompilation =
        (inp.pipeline_creation_flags & pipeline_creation_flags::FOR_PRECOMPILATION) != 0;
    let use_async = inp.caps_use_async_pipeline_creation != 0 && !for_precompilation;

    DawnGraphicsPipelinePlan {
        blend_on: blend_on as u8,
        blend_color_op,
        blend_color_src,
        blend_color_dst,
        blend_alpha_op,
        blend_alpha_src,
        blend_alpha_dst,

        color_format,
        color_write_mask,
        expand_resolve_texture: expand_resolve_texture as u8,

        has_depth_stencil: has_ds as u8,
        ds_format,
        depth_write_enabled,
        depth_compare,
        has_stencil: stencil_on as u8,
        stencil_front,
        stencil_back,
        stencil_read_mask: if stencil_on { inp.stencil_read_mask } else { 0 },
        stencil_write_mask: if stencil_on { inp.stencil_write_mask } else { 0 },

        storage_visibility,
        has_fragment_samplers: has_fragment_samplers as u8,
        use_single_texture_sampler_layout: use_single_texture_sampler_layout as u8,
        bind_group_layout_count,
        immediate_size,

        static_step_mode,
        append_step_mode,

        front_face: wgpu_front_face::CCW,
        cull_mode: wgpu_cull_mode::NONE,
        topology,
        strip_index_format,

        multisample_count: inp.sample_count as u32,
        multisample_mask: 0xFFFF_FFFF,

        for_precompilation: for_precompilation as u8,
        use_async: use_async as u8,
    }
}

/// Exact port of `DawnGraphicsPipeline::didAsyncCompilationFail` decision logic.
pub fn check_async_compilation_failed<'a>(
    has_async_info: bool,
    finished: bool,
    has_pipeline: bool,
    error_message: &'a str,
) -> Option<&'a str> {
    if has_async_info && finished && !has_pipeline {
        Some(if error_message.is_empty() {
            "Unknown error"
        } else {
            error_message
        })
    } else {
        None
    }
}

// ============================================================================
// DawnComputePipeline (`DawnComputePipeline.cpp`)
// ============================================================================

/// Kind of binding entry in a compute pipeline bind group layout.
pub mod compute_bgl_kind {
    pub const BUFFER: u8 = 0;
    pub const TEXTURE: u8 = 1;
    pub const STORAGE_TEXTURE: u8 = 2;
    pub const SAMPLER: u8 = 3;
}

/// Single planned `wgpu::BindGroupLayoutEntry` for `DawnComputePipeline::Make`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnComputeBglEntryPlan {
    pub binding: u32,
    pub visibility: u64,
    pub kind: u8,
    pub buffer_type: u32,
    pub texture_sample_type: u32,
    pub view_dimension: u32,
    pub storage_access: u32,
    pub storage_format: u32,
    pub sampler_type: u32,
}

/// Exact port of `DawnComputePipeline::Make` bind group layout entry construction.
///
/// `resource_types` contains `ComputeStep::ResourceType` values (`u8`).
/// `storage_texture_formats` has the same length and holds the resolved `wgpu::TextureFormat`
/// for `kWriteOnlyStorageTexture` entries (ignored for other resource types).
pub fn plan_compute_bind_group_layout(
    resource_types: &[u8],
    storage_texture_formats: &[u32],
) -> Vec<DawnComputeBglEntryPlan> {
    let mut cap = 0usize;
    for &rt in resource_types {
        cap += 1;
        if rt == compute_resource_type::SAMPLED_TEXTURE {
            cap += 1;
        }
    }

    let mut entries = Vec::with_capacity(cap);
    for (idx, &rt) in resource_types.iter().enumerate() {
        let binding = entries.len() as u32;
        match rt {
            compute_resource_type::UNIFORM_BUFFER => {
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::BUFFER,
                    buffer_type: wgpu_buffer_binding_type::UNIFORM,
                    ..Default::default()
                });
            }
            compute_resource_type::STORAGE_BUFFER | compute_resource_type::INDIRECT_BUFFER => {
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::BUFFER,
                    buffer_type: wgpu_buffer_binding_type::STORAGE,
                    ..Default::default()
                });
            }
            compute_resource_type::READ_ONLY_STORAGE_BUFFER => {
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::BUFFER,
                    buffer_type: wgpu_buffer_binding_type::READ_ONLY_STORAGE,
                    ..Default::default()
                });
            }
            compute_resource_type::READ_ONLY_TEXTURE => {
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::TEXTURE,
                    texture_sample_type: wgpu_texture_sample_type::FLOAT,
                    view_dimension: wgpu_texture_view_dimension::E2D,
                    ..Default::default()
                });
            }
            compute_resource_type::WRITE_ONLY_STORAGE_TEXTURE => {
                let fmt = storage_texture_formats.get(idx).copied().unwrap_or(0);
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::STORAGE_TEXTURE,
                    storage_access: wgpu_storage_texture_access::WRITE_ONLY,
                    view_dimension: wgpu_texture_view_dimension::E2D,
                    storage_format: fmt,
                    ..Default::default()
                });
            }
            compute_resource_type::SAMPLED_TEXTURE => {
                entries.push(DawnComputeBglEntryPlan {
                    binding,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::SAMPLER,
                    sampler_type: wgpu_sampler_binding_type::FILTERING,
                    ..Default::default()
                });
                entries.push(DawnComputeBglEntryPlan {
                    binding: binding + 1,
                    visibility: wgpu_shader_stage::COMPUTE,
                    kind: compute_bgl_kind::TEXTURE,
                    texture_sample_type: wgpu_texture_sample_type::FLOAT,
                    view_dimension: wgpu_texture_view_dimension::E2D,
                    ..Default::default()
                });
            }
            _ => {}
        }
    }

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_attributes_and_blend_mapping() {
        let mut attrs = Vec::new();
        let stride = build_vertex_attributes(&[1, 3, 18], &[8, 16, 4], 2, &mut attrs);
        assert_eq!(stride, 28);
        assert_eq!(attrs.len(), 3);
        assert_eq!(attrs[0].format, wgpu_vertex_format::FLOAT32X2);
        assert_eq!(attrs[0].offset, 0);
        assert_eq!(attrs[0].shader_location, 2);
        assert_eq!(attrs[1].format, wgpu_vertex_format::FLOAT32X4);
        assert_eq!(attrs[1].offset, 8);
        assert_eq!(attrs[1].shader_location, 3);
        assert_eq!(attrs[2].format, wgpu_vertex_format::UNORM8X4);
        assert_eq!(attrs[2].offset, 24);
        assert_eq!(attrs[2].shader_location, 4);

        // Dual source blend fallback to Zero when unsupported
        assert_eq!(blend_coeff_to_dawn_blend(false, 12), wgpu_blend_factor::ZERO);
        assert_eq!(blend_coeff_to_dawn_blend(true, 12), wgpu_blend_factor::SRC1);
        // Alpha slot remaps color factors to alpha factors
        assert_eq!(
            blend_coeff_to_dawn_blend_for_alpha(false, 2),
            wgpu_blend_factor::SRC_ALPHA
        );
        assert_eq!(
            blend_coeff_to_dawn_blend_for_alpha(false, 5),
            wgpu_blend_factor::ONE_MINUS_DST_ALPHA
        );
    }

    #[test]
    fn graphics_pipeline_plan_comprehensive() {
        let inp = DawnGraphicsPipelineInput {
            has_fragment_sksl: 1,
            dual_source_blending: 1,
            blend_equation: 0, // Add
            blend_src_coeff: 1, // One
            blend_dst_coeff: 7, // ISA
            blend_writes_color: 1,
            color_format: TextureFormat::RGBA8 as u8,
            resolve_format: TextureFormat::RGBA8 as u8,
            resolve_load_op: load_op::LOAD,
            load_op_affects_msaa_pipelines: 1,
            ds_format: TextureFormat::D24S8 as u8,
            depth_enabled: 1,
            depth_write_enabled: 1,
            depth_compare_op: 3, // GEqual
            stencil_enabled: 1,
            stencil_front_compare: 0,
            stencil_front_fail: 0,
            stencil_front_depth_fail: 0,
            stencil_front_pass: 2, // Replace
            stencil_back_compare: 0,
            stencil_back_fail: 0,
            stencil_back_depth_fail: 0,
            stencil_back_pass: 2,
            stencil_read_mask: 0xFF,
            stencil_write_mask: 0xFF,
            vs_uses_storage: 1,
            fs_uses_storage: 1,
            num_textures_and_samplers: 2,
            first_sampler_is_immutable: 0,
            use_push_constants: 1,
            static_stride: 16,
            append_stride: 32,
            appends_vertices: 0,
            primitive_type: primitive_type::TRIANGLE_STRIP,
            sample_count: 4,
            caps_use_async_pipeline_creation: 1,
            pipeline_creation_flags: pipeline_creation_flags::NONE,
        };
        let plan = plan_graphics_pipeline(&inp);
        assert_eq!(plan.blend_on, 1);
        assert_eq!(plan.color_format, wgpu_texture_format::RGBA8_UNORM);
        assert_eq!(plan.color_write_mask, wgpu_color_write_mask::ALL);
        assert_eq!(plan.expand_resolve_texture, 1);
        assert_eq!(plan.has_depth_stencil, 1);
        assert_eq!(plan.depth_compare, wgpu_compare_function::GREATER_EQUAL);
        assert_eq!(plan.stencil_front.pass_op, wgpu_stencil_operation::REPLACE);
        assert_eq!(
            plan.storage_visibility,
            wgpu_shader_stage::VERTEX | wgpu_shader_stage::FRAGMENT
        );
        assert_eq!(plan.use_single_texture_sampler_layout, 1);
        assert_eq!(plan.bind_group_layout_count, 2);
        assert_eq!(plan.immediate_size, 32);
        assert_eq!(plan.static_step_mode, wgpu_vertex_step_mode::VERTEX);
        assert_eq!(plan.append_step_mode, wgpu_vertex_step_mode::INSTANCE);
        assert_eq!(plan.topology, wgpu_primitive_topology::TRIANGLE_STRIP);
        assert_eq!(plan.strip_index_format, wgpu_index_format::UINT16);
        assert_eq!(plan.use_async, 1);

        // Precompile forces synchronous creation
        let mut precomp = inp;
        precomp.pipeline_creation_flags = pipeline_creation_flags::FOR_PRECOMPILATION;
        assert_eq!(plan_graphics_pipeline(&precomp).use_async, 0);
    }

    #[test]
    fn compute_bind_group_layout_expansion() {
        let types = [
            compute_resource_type::UNIFORM_BUFFER,
            compute_resource_type::STORAGE_BUFFER,
            compute_resource_type::SAMPLED_TEXTURE,
            compute_resource_type::WRITE_ONLY_STORAGE_TEXTURE,
        ];
        let fmts = [0, 0, 0, wgpu_texture_format::RGBA8_UNORM];
        let entries = plan_compute_bind_group_layout(&types, &fmts);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].binding, 0);
        assert_eq!(entries[0].buffer_type, wgpu_buffer_binding_type::UNIFORM);
        assert_eq!(entries[1].binding, 1);
        assert_eq!(entries[1].buffer_type, wgpu_buffer_binding_type::STORAGE);
        assert_eq!(entries[2].binding, 2);
        assert_eq!(entries[2].kind, compute_bgl_kind::SAMPLER);
        assert_eq!(entries[3].binding, 3);
        assert_eq!(entries[3].kind, compute_bgl_kind::TEXTURE);
        assert_eq!(entries[4].binding, 4);
        assert_eq!(entries[4].kind, compute_bgl_kind::STORAGE_TEXTURE);
        assert_eq!(entries[4].storage_format, wgpu_texture_format::RGBA8_UNORM);
    }
}
