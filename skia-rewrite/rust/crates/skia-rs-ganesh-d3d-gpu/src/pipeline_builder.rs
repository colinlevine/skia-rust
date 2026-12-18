//! Graphics & compute pipeline state building, vertex input layout, blend/rasterizer/
//! depth-stencil state translation, HLSL compilation planning, RT adjust/flip uniform
//! calculation, and uniform data upload tracking.
//!
//! Covers: `GrD3DPipelineStateBuilder.cpp`, `GrD3DPipelineState.cpp`,
//! `GrD3DPipelineStateDataManager.cpp`.

use crate::d3d_constants::{
    BlendCoeff, BlendEquation, GrPrimitiveType, GrStencilOp, GrStencilTest, GrSurfaceOrigin,
    GrVertexAttribType, ShaderProgramKind, D3D12_BLEND_BLEND_FACTOR, D3D12_BLEND_DEST_ALPHA,
    D3D12_BLEND_DEST_COLOR, D3D12_BLEND_INV_BLEND_FACTOR, D3D12_BLEND_INV_DEST_ALPHA,
    D3D12_BLEND_INV_DEST_COLOR, D3D12_BLEND_INV_SRC1_ALPHA, D3D12_BLEND_INV_SRC1_COLOR,
    D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_INV_SRC_COLOR, D3D12_BLEND_ONE, D3D12_BLEND_OP_ADD,
    D3D12_BLEND_OP_REV_SUBTRACT, D3D12_BLEND_OP_SUBTRACT, D3D12_BLEND_SRC1_ALPHA,
    D3D12_BLEND_SRC1_COLOR, D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_SRC_COLOR, D3D12_BLEND_ZERO,
    D3D12_COLOR_WRITE_ENABLE_ALL, D3D12_COMPARISON_FUNC_ALWAYS, D3D12_COMPARISON_FUNC_EQUAL,
    D3D12_COMPARISON_FUNC_GREATER, D3D12_COMPARISON_FUNC_GREATER_EQUAL, D3D12_COMPARISON_FUNC_LESS,
    D3D12_COMPARISON_FUNC_LESS_EQUAL, D3D12_COMPARISON_FUNC_NEVER, D3D12_COMPARISON_FUNC_NOT_EQUAL,
    D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF, D3D12_CONSTANT_BUFFER_ALIGNMENT,
    D3D12_CULL_MODE_NONE, D3D12_DEPTH_WRITE_MASK_ZERO, D3D12_FILL_MODE_SOLID,
    D3D12_FILL_MODE_WIREFRAME, D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED,
    D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
    D3D12_PIPELINE_STATE_FLAG_NONE, D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE,
    D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
    D3D12_PRIMITIVE_TOPOLOGY_TYPE_UNDEFINED, D3D12_STENCIL_OP_DECR, D3D12_STENCIL_OP_DECR_SAT,
    D3D12_STENCIL_OP_INCR, D3D12_STENCIL_OP_INCR_SAT, D3D12_STENCIL_OP_INVERT,
    D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_REPLACE, D3D12_STENCIL_OP_ZERO, D3DCOMPILE_DEBUG,
    D3DCOMPILE_PACK_MATRIX_ROW_MAJOR, D3DCOMPILE_SKIP_OPTIMIZATION, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R16G16B16A16_SINT, DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_FORMAT_R16G16_FLOAT,
    DXGI_FORMAT_R16G16_SINT, DXGI_FORMAT_R16G16_UINT, DXGI_FORMAT_R16G16_UNORM,
    DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT,
    DXGI_FORMAT_R32G32B32A32_SINT, DXGI_FORMAT_R32G32B32_FLOAT, DXGI_FORMAT_R32G32B32_SINT,
    DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32_SINT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_SINT,
    DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R8G8B8A8_SINT, DXGI_FORMAT_R8G8B8A8_UINT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8_SINT, DXGI_FORMAT_R8G8_UINT, DXGI_FORMAT_R8_SINT,
    DXGI_FORMAT_R8_UINT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_UNKNOWN, HLSL_CACHE_TAG, SKSL_CACHE_TAG,
};

// ============================================================================
// Vertex attribute format & input layout (`setup_vertex_input_layout`)
// ============================================================================

/// Maps `GrVertexAttribType` to `DXGI_FORMAT` (`attrib_type_to_format`).
pub const fn attrib_type_to_dxgi_format(attrib_type: GrVertexAttribType) -> u32 {
    match attrib_type {
        GrVertexAttribType::Float => DXGI_FORMAT_R32_FLOAT,
        GrVertexAttribType::Float2 => DXGI_FORMAT_R32G32_FLOAT,
        GrVertexAttribType::Float3 => DXGI_FORMAT_R32G32B32_FLOAT,
        GrVertexAttribType::Float4 => DXGI_FORMAT_R32G32B32A32_FLOAT,
        GrVertexAttribType::Half => DXGI_FORMAT_R16_FLOAT,
        GrVertexAttribType::Half2 => DXGI_FORMAT_R16G16_FLOAT,
        GrVertexAttribType::Half4 => DXGI_FORMAT_R16G16B16A16_FLOAT,
        GrVertexAttribType::Int2 => DXGI_FORMAT_R32G32_SINT,
        GrVertexAttribType::Int3 => DXGI_FORMAT_R32G32B32_SINT,
        GrVertexAttribType::Int4 => DXGI_FORMAT_R32G32B32A32_SINT,
        GrVertexAttribType::Byte => DXGI_FORMAT_R8_SINT,
        GrVertexAttribType::Byte2 => DXGI_FORMAT_R8G8_SINT,
        GrVertexAttribType::Byte4 => DXGI_FORMAT_R8G8B8A8_SINT,
        GrVertexAttribType::UByte => DXGI_FORMAT_R8_UINT,
        GrVertexAttribType::UByte2 => DXGI_FORMAT_R8G8_UINT,
        GrVertexAttribType::UByte4 => DXGI_FORMAT_R8G8B8A8_UINT,
        GrVertexAttribType::UByteNorm => DXGI_FORMAT_R8_UNORM,
        GrVertexAttribType::UByte4Norm => DXGI_FORMAT_R8G8B8A8_UNORM,
        GrVertexAttribType::Short2 => DXGI_FORMAT_R16G16_SINT,
        GrVertexAttribType::Short4 => DXGI_FORMAT_R16G16B16A16_SINT,
        GrVertexAttribType::UShort2 => DXGI_FORMAT_R16G16_UINT,
        GrVertexAttribType::UShort2Norm => DXGI_FORMAT_R16G16_UNORM,
        GrVertexAttribType::Int => DXGI_FORMAT_R32_SINT,
        GrVertexAttribType::UInt => DXGI_FORMAT_R32_UINT,
        GrVertexAttribType::UShortNorm => DXGI_FORMAT_R16_UNORM,
        GrVertexAttribType::UShort4Norm => DXGI_FORMAT_R16G16B16A16_UNORM,
    }
}

/// Raw attribute input describing one vertex or instance attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexAttribInput {
    pub cpu_type: i32,
    pub offset: u32,
    pub is_instance: bool,
}

/// Planned `D3D12_INPUT_ELEMENT_DESC` (semantic name is always `"TEXCOORD"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputElementSpec {
    pub semantic_index: u32,
    pub format: u32,
    pub input_slot: u32,
    pub aligned_byte_offset: u32,
    pub input_slot_class: u32,
    pub instance_data_step_rate: u32,
}

/// Builds D3D12 input element descriptors matching `setup_vertex_input_layout`.
///
/// Vertex attributes occupy slot 0 (if present), followed by instance attributes on the next slot.
pub fn build_vertex_input_layout(attribs: &[VertexAttribInput]) -> Vec<InputElementSpec> {
    let has_vertex = attribs.iter().any(|a| !a.is_instance);
    let has_instance = attribs.iter().any(|a| a.is_instance);

    let mut slot_number = 0u32;
    let vertex_slot = if has_vertex {
        let s = slot_number;
        slot_number += 1;
        s
    } else {
        0
    };
    let instance_slot = if has_instance { slot_number } else { 0 };

    let mut out = Vec::with_capacity(attribs.len());
    let mut current_attrib = 0u32;

    for a in attribs.iter().filter(|a| !a.is_instance) {
        let fmt = GrVertexAttribType::from_i32(a.cpu_type)
            .map(attrib_type_to_dxgi_format)
            .unwrap_or(DXGI_FORMAT_UNKNOWN);
        out.push(InputElementSpec {
            semantic_index: current_attrib,
            format: fmt,
            input_slot: vertex_slot,
            aligned_byte_offset: a.offset,
            input_slot_class: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            instance_data_step_rate: 0,
        });
        current_attrib += 1;
    }

    for a in attribs.iter().filter(|a| a.is_instance) {
        let fmt = GrVertexAttribType::from_i32(a.cpu_type)
            .map(attrib_type_to_dxgi_format)
            .unwrap_or(DXGI_FORMAT_UNKNOWN);
        out.push(InputElementSpec {
            semantic_index: current_attrib,
            format: fmt,
            input_slot: instance_slot,
            aligned_byte_offset: a.offset,
            input_slot_class: D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA,
            instance_data_step_rate: 1,
        });
        current_attrib += 1;
    }

    out
}

// ============================================================================
// Blend state (`fill_in_blend_state`)
// ============================================================================

/// Matches `skgpu::BlendShouldDisable`.
pub const fn blend_should_disable(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
) -> bool {
    matches!(equation, BlendEquation::Add | BlendEquation::Subtract)
        && matches!(src_coeff, BlendCoeff::One)
        && matches!(dst_coeff, BlendCoeff::Zero)
}

/// Maps `skgpu::BlendCoeff` to `D3D12_BLEND` (`blend_coeff_to_d3d_blend`).
pub const fn blend_coeff_to_d3d_blend(coeff: BlendCoeff) -> u32 {
    match coeff {
        BlendCoeff::Zero | BlendCoeff::Illegal => D3D12_BLEND_ZERO,
        BlendCoeff::One => D3D12_BLEND_ONE,
        BlendCoeff::SC => D3D12_BLEND_SRC_COLOR,
        BlendCoeff::ISC => D3D12_BLEND_INV_SRC_COLOR,
        BlendCoeff::DC => D3D12_BLEND_DEST_COLOR,
        BlendCoeff::IDC => D3D12_BLEND_INV_DEST_COLOR,
        BlendCoeff::SA => D3D12_BLEND_SRC_ALPHA,
        BlendCoeff::ISA => D3D12_BLEND_INV_SRC_ALPHA,
        BlendCoeff::DA => D3D12_BLEND_DEST_ALPHA,
        BlendCoeff::IDA => D3D12_BLEND_INV_DEST_ALPHA,
        BlendCoeff::ConstC => D3D12_BLEND_BLEND_FACTOR,
        BlendCoeff::IConstC => D3D12_BLEND_INV_BLEND_FACTOR,
        BlendCoeff::S2C => D3D12_BLEND_SRC1_COLOR,
        BlendCoeff::IS2C => D3D12_BLEND_INV_SRC1_COLOR,
        BlendCoeff::S2A => D3D12_BLEND_SRC1_ALPHA,
        BlendCoeff::IS2A => D3D12_BLEND_INV_SRC1_ALPHA,
    }
}

/// Maps `skgpu::BlendCoeff` to `D3D12_BLEND` for alpha channel (`blend_coeff_to_d3d_blend_for_alpha`).
pub const fn blend_coeff_to_d3d_blend_for_alpha(coeff: BlendCoeff) -> u32 {
    match coeff {
        BlendCoeff::SC => D3D12_BLEND_SRC_ALPHA,
        BlendCoeff::ISC => D3D12_BLEND_INV_SRC_ALPHA,
        BlendCoeff::DC => D3D12_BLEND_DEST_ALPHA,
        BlendCoeff::IDC => D3D12_BLEND_INV_DEST_ALPHA,
        BlendCoeff::S2C => D3D12_BLEND_SRC1_ALPHA,
        BlendCoeff::IS2C => D3D12_BLEND_INV_SRC1_ALPHA,
        other => blend_coeff_to_d3d_blend(other),
    }
}

/// Maps `skgpu::BlendEquation` to `D3D12_BLEND_OP` (`blend_equation_to_d3d_op`).
pub const fn blend_equation_to_d3d_op(equation: BlendEquation) -> u32 {
    match equation {
        BlendEquation::Add => D3D12_BLEND_OP_ADD,
        BlendEquation::Subtract => D3D12_BLEND_OP_SUBTRACT,
        BlendEquation::ReverseSubtract => D3D12_BLEND_OP_REV_SUBTRACT,
        BlendEquation::Illegal => D3D12_BLEND_OP_ADD,
    }
}

/// Planned `D3D12_BLEND_DESC` (RT[0]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlendDescPlan {
    pub alpha_to_coverage_enable: bool,
    pub independent_blend_enable: bool,
    pub blend_enable: bool,
    pub src_blend: u32,
    pub dest_blend: u32,
    pub blend_op: u32,
    pub src_blend_alpha: u32,
    pub dest_blend_alpha: u32,
    pub blend_op_alpha: u32,
    pub render_target_write_mask: u8,
}

/// Builds `D3D12_BLEND_DESC` fields (`fill_in_blend_state`).
pub const fn build_blend_desc(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    writes_color: bool,
) -> BlendDescPlan {
    let blend_off = blend_should_disable(equation, src_coeff, dst_coeff);
    let write_mask = if writes_color {
        D3D12_COLOR_WRITE_ENABLE_ALL
    } else {
        0
    };
    if blend_off {
        BlendDescPlan {
            alpha_to_coverage_enable: false,
            independent_blend_enable: false,
            blend_enable: false,
            src_blend: 0,
            dest_blend: 0,
            blend_op: 0,
            src_blend_alpha: 0,
            dest_blend_alpha: 0,
            blend_op_alpha: 0,
            render_target_write_mask: write_mask,
        }
    } else {
        let op = blend_equation_to_d3d_op(equation);
        BlendDescPlan {
            alpha_to_coverage_enable: false,
            independent_blend_enable: false,
            blend_enable: true,
            src_blend: blend_coeff_to_d3d_blend(src_coeff),
            dest_blend: blend_coeff_to_d3d_blend(dst_coeff),
            blend_op: op,
            src_blend_alpha: blend_coeff_to_d3d_blend_for_alpha(src_coeff),
            dest_blend_alpha: blend_coeff_to_d3d_blend_for_alpha(dst_coeff),
            blend_op_alpha: op,
            render_target_write_mask: write_mask,
        }
    }
}

// ============================================================================
// Rasterizer state (`fill_in_rasterizer_state`)
// ============================================================================

/// Planned `D3D12_RASTERIZER_DESC`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterizerDescPlan {
    pub fill_mode: u32,
    pub cull_mode: u32,
    pub front_counter_clockwise: bool,
    pub depth_bias: i32,
    pub depth_bias_clamp: f32,
    pub slope_scaled_depth_bias: f32,
    pub depth_clip_enable: bool,
    pub multisample_enable: bool,
    pub antialiased_line_enable: bool,
    pub forced_sample_count: u32,
    pub conservative_raster: u32,
}

/// Builds `D3D12_RASTERIZER_DESC` fields (`fill_in_rasterizer_state`).
pub const fn build_rasterizer_desc(
    caps_wireframe_mode: bool,
    pipeline_wireframe: bool,
    multisample_enable: bool,
) -> RasterizerDescPlan {
    RasterizerDescPlan {
        fill_mode: if caps_wireframe_mode || pipeline_wireframe {
            D3D12_FILL_MODE_WIREFRAME
        } else {
            D3D12_FILL_MODE_SOLID
        },
        cull_mode: D3D12_CULL_MODE_NONE,
        front_counter_clockwise: true,
        depth_bias: 0,
        depth_bias_clamp: 0.0,
        slope_scaled_depth_bias: 0.0,
        depth_clip_enable: false,
        multisample_enable,
        antialiased_line_enable: false,
        forced_sample_count: 0,
        conservative_raster: D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF,
    }
}

// ============================================================================
// Depth-stencil state (`fill_in_depth_stencil_state`)
// ============================================================================

/// Maps `GrStencilOp` to `D3D12_STENCIL_OP` (`stencil_op_to_d3d_op`).
pub const fn stencil_op_to_d3d_op(op: GrStencilOp) -> u32 {
    match op {
        GrStencilOp::Keep => D3D12_STENCIL_OP_KEEP,
        GrStencilOp::Zero => D3D12_STENCIL_OP_ZERO,
        GrStencilOp::Replace => D3D12_STENCIL_OP_REPLACE,
        GrStencilOp::Invert => D3D12_STENCIL_OP_INVERT,
        GrStencilOp::IncWrap => D3D12_STENCIL_OP_INCR,
        GrStencilOp::DecWrap => D3D12_STENCIL_OP_DECR,
        GrStencilOp::IncClamp => D3D12_STENCIL_OP_INCR_SAT,
        GrStencilOp::DecClamp => D3D12_STENCIL_OP_DECR_SAT,
    }
}

/// Maps `GrStencilTest` to `D3D12_COMPARISON_FUNC` (`stencil_test_to_d3d_func`).
pub const fn stencil_test_to_d3d_func(test: GrStencilTest) -> u32 {
    match test {
        GrStencilTest::Always => D3D12_COMPARISON_FUNC_ALWAYS,
        GrStencilTest::Never => D3D12_COMPARISON_FUNC_NEVER,
        GrStencilTest::Greater => D3D12_COMPARISON_FUNC_GREATER,
        GrStencilTest::GEqual => D3D12_COMPARISON_FUNC_GREATER_EQUAL,
        GrStencilTest::Less => D3D12_COMPARISON_FUNC_LESS,
        GrStencilTest::LEqual => D3D12_COMPARISON_FUNC_LESS_EQUAL,
        GrStencilTest::Equal => D3D12_COMPARISON_FUNC_EQUAL,
        GrStencilTest::NotEqual => D3D12_COMPARISON_FUNC_NOT_EQUAL,
    }
}

/// Input describing one `GrStencilSettings::Face`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StencilFaceInput {
    pub test_mask: u8,
    pub write_mask: u8,
    pub fail_op: u8,
    pub pass_op: u8,
    pub test: u16,
}

/// Planned `D3D12_DEPTH_STENCILOP_DESC`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StencilOpDescPlan {
    pub stencil_fail_op: u32,
    pub stencil_depth_fail_op: u32,
    pub stencil_pass_op: u32,
    pub stencil_func: u32,
}

/// Planned `D3D12_DEPTH_STENCIL_DESC`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthStencilDescPlan {
    pub depth_enable: bool,
    pub depth_write_mask: u32,
    pub depth_func: u32,
    pub stencil_enable: bool,
    pub stencil_read_mask: u8,
    pub stencil_write_mask: u8,
    pub front_face: StencilOpDescPlan,
    pub back_face: StencilOpDescPlan,
}

const fn setup_stencil_face(face: StencilFaceInput) -> StencilOpDescPlan {
    let fail = stencil_op_to_d3d_op(GrStencilOp::from_u8(face.fail_op));
    let pass = stencil_op_to_d3d_op(GrStencilOp::from_u8(face.pass_op));
    let func = stencil_test_to_d3d_func(GrStencilTest::from_u16(face.test));
    StencilOpDescPlan {
        stencil_fail_op: fail,
        stencil_depth_fail_op: fail,
        stencil_pass_op: pass,
        stencil_func: func,
    }
}

/// Builds `D3D12_DEPTH_STENCIL_DESC` fields (`fill_in_depth_stencil_state`).
pub const fn build_depth_stencil_desc(
    stencil_disabled: bool,
    two_sided: bool,
    front_face: StencilFaceInput,
    back_face: StencilFaceInput,
) -> DepthStencilDescPlan {
    if stencil_disabled {
        DepthStencilDescPlan {
            depth_enable: false,
            depth_write_mask: D3D12_DEPTH_WRITE_MASK_ZERO,
            depth_func: D3D12_COMPARISON_FUNC_NEVER,
            stencil_enable: false,
            stencil_read_mask: 0,
            stencil_write_mask: 0,
            front_face: StencilOpDescPlan {
                stencil_fail_op: 0,
                stencil_depth_fail_op: 0,
                stencil_pass_op: 0,
                stencil_func: 0,
            },
            back_face: StencilOpDescPlan {
                stencil_fail_op: 0,
                stencil_depth_fail_op: 0,
                stencil_pass_op: 0,
                stencil_func: 0,
            },
        }
    } else if two_sided {
        DepthStencilDescPlan {
            depth_enable: false,
            depth_write_mask: D3D12_DEPTH_WRITE_MASK_ZERO,
            depth_func: D3D12_COMPARISON_FUNC_NEVER,
            stencil_enable: true,
            stencil_read_mask: front_face.test_mask,
            stencil_write_mask: front_face.write_mask,
            front_face: setup_stencil_face(front_face),
            back_face: setup_stencil_face(back_face),
        }
    } else {
        let f = setup_stencil_face(front_face);
        DepthStencilDescPlan {
            depth_enable: false,
            depth_write_mask: D3D12_DEPTH_WRITE_MASK_ZERO,
            depth_func: D3D12_COMPARISON_FUNC_NEVER,
            stencil_enable: true,
            stencil_read_mask: front_face.test_mask,
            stencil_write_mask: front_face.write_mask,
            front_face: f,
            back_face: f,
        }
    }
}

// ============================================================================
// Primitive topology type & PSO metadata (`create_pipeline_state`)
// ============================================================================

/// Maps `GrPrimitiveType` to `D3D12_PRIMITIVE_TOPOLOGY_TYPE` (`gr_primitive_type_to_d3d`).
pub const fn primitive_type_to_d3d_topology_type(primitive_type: GrPrimitiveType) -> u32 {
    match primitive_type {
        GrPrimitiveType::Triangles | GrPrimitiveType::TriangleStrip => {
            D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE
        }
        GrPrimitiveType::Points => D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT,
        GrPrimitiveType::Lines | GrPrimitiveType::LineStrip => D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE,
    }
}

pub const fn raw_primitive_type_to_d3d_topology_type(raw: u8) -> u32 {
    match GrPrimitiveType::from_u8(raw) {
        Some(p) => primitive_type_to_d3d_topology_type(p),
        None => D3D12_PRIMITIVE_TOPOLOGY_TYPE_UNDEFINED,
    }
}

/// Static PSO fields matching `create_pipeline_state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphicsPsoMetaPlan {
    pub sample_mask: u32,
    pub ib_strip_cut_value: u32,
    pub primitive_topology_type: u32,
    pub num_render_targets: u32,
    pub rtv_format: u32,
    pub dsv_format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub node_mask: u32,
    pub flags: u32,
}

pub const fn plan_graphics_pso_meta(
    primitive_type_raw: u8,
    rt_format: u32,
    dsv_format: u32,
    num_samples: u32,
    sample_quality_pattern: u32,
) -> GraphicsPsoMetaPlan {
    GraphicsPsoMetaPlan {
        sample_mask: u32::MAX,
        ib_strip_cut_value: D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED,
        primitive_topology_type: raw_primitive_type_to_d3d_topology_type(primitive_type_raw),
        num_render_targets: 1,
        rtv_format: rt_format,
        dsv_format,
        sample_count: num_samples,
        sample_quality: sample_quality_pattern,
        node_mask: 0,
        flags: D3D12_PIPELINE_STATE_FLAG_NONE,
    }
}

// ============================================================================
// HLSL shader compilation & persistent cache strategy
// ============================================================================

/// Planned `D3DCompile` target profile and compile flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HlslCompilePlan {
    pub target_profile: &'static str,
    pub entry_point: &'static str,
    pub compile_flags: u32,
    pub is_valid: bool,
}

/// Plans `D3DCompile` arguments for VS, PS, and CS (`GrCompileHLSLShader` / `MakeComputePipeline`).
pub const fn plan_hlsl_compile(kind: ShaderProgramKind, is_debug: bool) -> HlslCompilePlan {
    let debug_flags = if is_debug {
        D3DCOMPILE_DEBUG | D3DCOMPILE_SKIP_OPTIMIZATION
    } else {
        0
    };
    match kind {
        ShaderProgramKind::Vertex => HlslCompilePlan {
            target_profile: "vs_5_1\0",
            entry_point: "main\0",
            compile_flags: debug_flags | D3DCOMPILE_PACK_MATRIX_ROW_MAJOR,
            is_valid: true,
        },
        ShaderProgramKind::Fragment => HlslCompilePlan {
            target_profile: "ps_5_1\0",
            entry_point: "main\0",
            compile_flags: debug_flags | D3DCOMPILE_PACK_MATRIX_ROW_MAJOR,
            is_valid: true,
        },
        ShaderProgramKind::Compute => HlslCompilePlan {
            target_profile: "cs_5_1\0",
            entry_point: "main\0",
            compile_flags: debug_flags,
            is_valid: true,
        },
    }
}

/// Decision for persistent shader cache lookup in `GrD3DPipelineStateBuilder::finalize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ShaderCacheLoadMode {
    CompileFromGeneratedSksl = 0,
    TryLoadHlsl = 1,
    TryLoadSksl = 2,
}

/// Plans shader cache load path from the four-byte cache tag.
pub const fn plan_shader_cache_load(shader_type_tag: u32) -> ShaderCacheLoadMode {
    if shader_type_tag == HLSL_CACHE_TAG {
        ShaderCacheLoadMode::TryLoadHlsl
    } else if shader_type_tag == SKSL_CACHE_TAG {
        ShaderCacheLoadMode::TryLoadSksl
    } else {
        ShaderCacheLoadMode::CompileFromGeneratedSksl
    }
}

/// Returns the four-byte tag to store in persistent cache (`kSKSL_Tag` vs `kHLSL_Tag`).
pub const fn select_shader_cache_store_tag(cache_sksl: bool) -> u32 {
    if cache_sksl {
        SKSL_CACHE_TAG
    } else {
        HLSL_CACHE_TAG
    }
}

/// Secondary fragment color layout qualifier (`finalizeFragmentSecondaryColor`).
pub const SECONDARY_COLOR_LAYOUT_QUALIFIER: &str = "location = 0, index = 1\0";

// ============================================================================
// Pipeline state RT uniform adjustment (`GrD3DPipelineState.cpp`)
// ============================================================================

/// Result of computing render-target adjust & flip uniforms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RtUniformsUpdate {
    pub changed: bool,
    pub rt_adjust: [f32; 4],
    pub rt_flip: [f32; 2],
}

/// Computes `SkSL::Compiler::GetRTAdjustVector(dimensions, flip)` and
/// `SkSL::Compiler::GetRTFlipVector(height, !flip)` where `flip = (origin == TopLeft)`.
pub fn compute_rt_uniforms(
    prev_width: i32,
    prev_height: i32,
    prev_origin: i32,
    width: i32,
    height: i32,
    origin: GrSurfaceOrigin,
) -> RtUniformsUpdate {
    if prev_width == width && prev_height == height && prev_origin == origin as i32 {
        return RtUniformsUpdate {
            changed: false,
            rt_adjust: [0.0; 4],
            rt_flip: [0.0; 2],
        };
    }

    // D3D framebuffer space has (0, 0) at top-left, NDC (-1, -1) at bottom-left,
    // so we flip Y when origin is kTopLeft.
    let flip = matches!(origin, GrSurfaceOrigin::TopLeft);
    let w = width as f32;
    let h = height as f32;

    let mut rt_adjust = [2.0 / w, -1.0, 2.0 / h, -1.0];
    if flip {
        rt_adjust[2] = -rt_adjust[2];
        rt_adjust[3] = -rt_adjust[3];
    }

    // Framebuffer space has origin top-left, so RTFlip uses `!flip`.
    let rt_flip_y = !flip;
    let rt_flip = if rt_flip_y {
        [h, -1.0]
    } else {
        [0.0, 1.0]
    };

    RtUniformsUpdate {
        changed: true,
        rt_adjust,
        rt_flip,
    }
}

// ============================================================================
// Pipeline state data manager (`GrD3DPipelineStateDataManager.cpp`)
// ============================================================================

/// Aligns a constant buffer byte size up to D3D12's 256-byte constant buffer alignment.
pub const fn align_constant_buffer_size(size: usize) -> usize {
    let align = D3D12_CONSTANT_BUFFER_ALIGNMENT;
    (size + (align - 1)) & !(align - 1)
}

/// Safe Rust upload state tracker for `GrD3DPipelineStateDataManager`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstantDataUploadPlan {
    pub needs_upload: bool,
    pub aligned_size: usize,
    pub cached_address: u64,
}

/// Plans `GrD3DPipelineStateDataManager::uploadConstants`.
pub const fn plan_constant_data_upload(
    uniforms_dirty: bool,
    uniform_size: u32,
    cached_address: u64,
) -> ConstantDataUploadPlan {
    ConstantDataUploadPlan {
        needs_upload: uniforms_dirty,
        aligned_size: align_constant_buffer_size(uniform_size as usize),
        cached_address,
    }
}
