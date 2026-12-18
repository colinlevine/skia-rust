//! Graphite Metal graphics & compute pipeline descriptor planning
//! (`MtlGraphicsPipeline.mm`, `MtlComputePipeline.mm`, `MtlGraphiteUtils.mm`).

use crate::formats::texture_format_to_mtl_pixel_format;
use crate::types::{
    mtl_color_write_mask, mtl_pixel_format as pf, pipeline_bindings, BlendCoeff, BlendEquation,
    MtlBlendFactor, MtlBlendOperation, MtlVertexFormatId, MtlVertexStepFunction, SampleCount,
    TextureFormat, VertexAttribType, MTL_LANGUAGE_VERSION_2_3,
};

/// Embedded MSL shader text used by `MtlGraphicsPipeline::MakeLoadMSAAPipeline`
/// (NUL-terminated for zero-copy C FFI access).
pub const LOAD_MSAA_SHADER_MSL_BYTES: &[u8] = concat!(
    "#include <metal_stdlib>\n",
    "#include <simd/simd.h>\n",
    "using namespace metal;",
    "typedef struct {",
    "float4 position [[position]];",
    "} VertexOutput;",
    "vertex VertexOutput vertexMain(uint vertexID [[vertex_id]]) {",
    "VertexOutput out;",
    "float2 position = float2(float(vertexID >> 1), float(vertexID & 1));",
    "out.position = float4(2.0 * position - 1.0, 0.0, 1.0);",
    "return out;",
    "}",
    "fragment float4 fragmentMain(VertexOutput in [[stage_in]],",
    "texture2d<half> colorMap [[texture(0)]]) {",
    "uint2 coords = uint2(in.position.x, in.position.y);",
    "half4 colorSample   = colorMap.read(coords);",
    "return float4(colorSample);",
    "}",
    "\0"
)
.as_bytes();

/// Default Metal shader entry point names (NUL-terminated).
pub const VERTEX_ENTRY_POINT_CSTR: &[u8] = b"vertexMain\0";
pub const FRAGMENT_ENTRY_POINT_CSTR: &[u8] = b"fragmentMain\0";
pub const COMPUTE_ENTRY_POINT_CSTR: &[u8] = b"computeMain\0";

/// Returns the `MTLLanguageVersion` used by `MtlCompileShaderLibrary`.
pub const fn graphite_mtl_language_version() -> u32 {
    MTL_LANGUAGE_VERSION_2_3
}

/// Maps `VertexAttribType` to our SDK-independent `MtlVertexFormatId`.
/// Mirrors `attribute_type_to_mtlformat` in `MtlGraphicsPipeline.mm`.
pub const fn attribute_type_to_mtl_vertex_format(ty: VertexAttribType) -> MtlVertexFormatId {
    match ty {
        VertexAttribType::Float => MtlVertexFormatId::Float,
        VertexAttribType::Float2 => MtlVertexFormatId::Float2,
        VertexAttribType::Float3 => MtlVertexFormatId::Float3,
        VertexAttribType::Float4 => MtlVertexFormatId::Float4,
        VertexAttribType::Half => MtlVertexFormatId::Half,
        VertexAttribType::Half2 => MtlVertexFormatId::Half2,
        VertexAttribType::Half4 => MtlVertexFormatId::Half4,
        VertexAttribType::Int2 => MtlVertexFormatId::Int2,
        VertexAttribType::Int3 => MtlVertexFormatId::Int3,
        VertexAttribType::Int4 => MtlVertexFormatId::Int4,
        VertexAttribType::UInt2 => MtlVertexFormatId::UInt2,
        VertexAttribType::Byte => MtlVertexFormatId::Char,
        VertexAttribType::Byte2 => MtlVertexFormatId::Char2,
        VertexAttribType::Byte4 => MtlVertexFormatId::Char4,
        VertexAttribType::UByte => MtlVertexFormatId::UChar,
        VertexAttribType::UByte2 => MtlVertexFormatId::UChar2,
        VertexAttribType::UByte4 => MtlVertexFormatId::UChar4,
        VertexAttribType::UByteNorm => MtlVertexFormatId::UCharNormalized,
        VertexAttribType::UByte4Norm => MtlVertexFormatId::UChar4Normalized,
        VertexAttribType::Short2 => MtlVertexFormatId::Short2,
        VertexAttribType::Short4 => MtlVertexFormatId::Short4,
        VertexAttribType::UShort2 => MtlVertexFormatId::UShort2,
        VertexAttribType::UShort2Norm => MtlVertexFormatId::UShort2Normalized,
        VertexAttribType::Int => MtlVertexFormatId::Int,
        VertexAttribType::UInt => MtlVertexFormatId::UInt,
        VertexAttribType::UShortNorm => MtlVertexFormatId::UShortNormalized,
        VertexAttribType::UShort4Norm => MtlVertexFormatId::UShort4Normalized,
    }
}

/// Planned `MTLVertexAttributeDescriptor` entry.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexAttributePlan {
    pub attribute_index: u32,
    pub format: MtlVertexFormatId,
    pub offset: usize,
    pub buffer_index: u32,
}

/// Planned `MTLVertexBufferLayoutDescriptor` entry.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexBufferLayoutPlan {
    pub enabled: bool,
    pub buffer_index: u32,
    pub step_function: MtlVertexStepFunction,
    pub step_rate: u32,
    pub stride: usize,
}

/// Complete planned `MTLVertexDescriptor` layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VertexDescriptorPlan {
    pub attributes: Vec<VertexAttributePlan>,
    pub static_layout: VertexBufferLayoutPlan,
    pub append_layout: VertexBufferLayoutPlan,
}

/// Mirrors `create_vertex_descriptor` in `MtlGraphicsPipeline.mm`.
pub fn plan_vertex_descriptor(
    append_step_func: MtlVertexStepFunction,
    static_attrs: &[VertexAttribType],
    append_attrs: &[VertexAttribType],
) -> VertexDescriptorPlan {
    let mut attributes = Vec::with_capacity(static_attrs.len() + append_attrs.len());
    let mut attr_index = 0u32;

    let mut static_offset = 0usize;
    for &attr in static_attrs {
        attributes.push(VertexAttributePlan {
            attribute_index: attr_index,
            format: attribute_type_to_mtl_vertex_format(attr),
            offset: static_offset,
            buffer_index: pipeline_bindings::STATIC_DATA_BUFFER_INDEX,
        });
        static_offset += attr.size_align4();
        attr_index += 1;
    }

    let static_layout = VertexBufferLayoutPlan {
        enabled: static_offset > 0,
        buffer_index: pipeline_bindings::STATIC_DATA_BUFFER_INDEX,
        step_function: MtlVertexStepFunction::PerVertex,
        step_rate: 1,
        stride: static_offset,
    };

    let mut append_offset = 0usize;
    for &attr in append_attrs {
        attributes.push(VertexAttributePlan {
            attribute_index: attr_index,
            format: attribute_type_to_mtl_vertex_format(attr),
            offset: append_offset,
            buffer_index: pipeline_bindings::APPEND_DATA_BUFFER_INDEX,
        });
        append_offset += attr.size_align4();
        attr_index += 1;
    }

    let append_layout = VertexBufferLayoutPlan {
        enabled: append_offset > 0,
        buffer_index: pipeline_bindings::APPEND_DATA_BUFFER_INDEX,
        step_function: append_step_func,
        step_rate: 1,
        stride: append_offset,
    };

    VertexDescriptorPlan {
        attributes,
        static_layout,
        append_layout,
    }
}

/// Mirrors `skgpu::BlendShouldDisable` (`src/gpu/Blend.h`).
pub const fn blend_should_disable(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
) -> bool {
    matches!(equation, BlendEquation::Add | BlendEquation::Subtract)
        && matches!(src_coeff, BlendCoeff::One)
        && matches!(dst_coeff, BlendCoeff::Zero)
}

/// Mirrors `blend_coeff_to_mtl_blend` in `MtlGraphicsPipeline.mm`.
pub const fn blend_coeff_to_mtl(coeff: BlendCoeff) -> MtlBlendFactor {
    match coeff {
        BlendCoeff::Zero | BlendCoeff::Illegal => MtlBlendFactor::Zero,
        BlendCoeff::One => MtlBlendFactor::One,
        BlendCoeff::SC => MtlBlendFactor::SourceColor,
        BlendCoeff::ISC => MtlBlendFactor::OneMinusSourceColor,
        BlendCoeff::DC => MtlBlendFactor::DestinationColor,
        BlendCoeff::IDC => MtlBlendFactor::OneMinusDestinationColor,
        BlendCoeff::SA => MtlBlendFactor::SourceAlpha,
        BlendCoeff::ISA => MtlBlendFactor::OneMinusSourceAlpha,
        BlendCoeff::DA => MtlBlendFactor::DestinationAlpha,
        BlendCoeff::IDA => MtlBlendFactor::OneMinusDestinationAlpha,
        BlendCoeff::ConstC => MtlBlendFactor::BlendColor,
        BlendCoeff::IConstC => MtlBlendFactor::OneMinusBlendColor,
        BlendCoeff::S2C => MtlBlendFactor::Source1Color,
        BlendCoeff::IS2C => MtlBlendFactor::OneMinusSource1Color,
        BlendCoeff::S2A => MtlBlendFactor::Source1Alpha,
        BlendCoeff::IS2A => MtlBlendFactor::OneMinusSource1Alpha,
    }
}

/// Mirrors `blend_equation_to_mtl_blend_op` in `MtlGraphicsPipeline.mm`.
pub const fn blend_equation_to_mtl(equation: BlendEquation) -> Option<MtlBlendOperation> {
    match equation {
        BlendEquation::Add => Some(MtlBlendOperation::Add),
        BlendEquation::Subtract => Some(MtlBlendOperation::Subtract),
        BlendEquation::ReverseSubtract => Some(MtlBlendOperation::ReverseSubtract),
        _ => None,
    }
}

/// Planned `MTLRenderPipelineColorAttachmentDescriptor` + depth/stencil pixel formats
/// for `MtlGraphicsPipeline::Make`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphicsPipelineAttachmentPlan {
    pub color_pixel_format: u32,
    pub blending_enabled: bool,
    pub source_rgb_blend_factor: MtlBlendFactor,
    pub destination_rgb_blend_factor: MtlBlendFactor,
    pub rgb_blend_operation: MtlBlendOperation,
    pub source_alpha_blend_factor: MtlBlendFactor,
    pub destination_alpha_blend_factor: MtlBlendFactor,
    pub alpha_blend_operation: MtlBlendOperation,
    pub write_mask: u32,
    pub raster_sample_count: u32,
    pub depth_attachment_pixel_format: u32,
    pub stencil_attachment_pixel_format: u32,
}

/// Mirrors `create_color_attachment` + attachment setup in `MtlGraphicsPipeline::Make`.
pub const fn plan_graphics_pipeline_attachments(
    color_format: TextureFormat,
    ds_format: TextureFormat,
    color_sample_count: SampleCount,
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    writes_color: bool,
) -> GraphicsPipelineAttachmentPlan {
    let color_pixel_format = texture_format_to_mtl_pixel_format(color_format);
    let blending_enabled = !blend_should_disable(equation, src_coeff, dst_coeff);

    let (src_factor, dst_factor, blend_op) = if blending_enabled {
        let op = match blend_equation_to_mtl(equation) {
            Some(op) => op,
            None => MtlBlendOperation::Add,
        };
        (
            blend_coeff_to_mtl(src_coeff),
            blend_coeff_to_mtl(dst_coeff),
            op,
        )
    } else {
        (
            MtlBlendFactor::One,
            MtlBlendFactor::Zero,
            MtlBlendOperation::Add,
        )
    };

    let write_mask = if writes_color {
        mtl_color_write_mask::ALL
    } else {
        mtl_color_write_mask::NONE
    };

    let ds_mtl = texture_format_to_mtl_pixel_format(ds_format);
    let depth_attachment_pixel_format = if ds_format.has_depth() {
        ds_mtl
    } else {
        pf::INVALID
    };
    let stencil_attachment_pixel_format = if ds_format.has_stencil() {
        ds_mtl
    } else {
        pf::INVALID
    };

    GraphicsPipelineAttachmentPlan {
        color_pixel_format,
        blending_enabled,
        source_rgb_blend_factor: src_factor,
        destination_rgb_blend_factor: dst_factor,
        rgb_blend_operation: blend_op,
        source_alpha_blend_factor: src_factor,
        destination_alpha_blend_factor: dst_factor,
        alpha_blend_operation: blend_op,
        write_mask,
        raster_sample_count: color_sample_count as u32,
        depth_attachment_pixel_format,
        stencil_attachment_pixel_format,
    }
}

/// Aligns compute threadgroup memory length up to Metal's required 16-byte alignment
/// (`SkAlignTo(wgBuf.size, 16u)` in `MtlCommandBuffer::onAddComputePass`).
pub const fn align_threadgroup_memory_length(size: usize) -> usize {
    (size + 15) & !15
}
