//! Safe Rust pipeline descriptor mapping, dynamic scissor, RT-adjust/flip,
//! stencil reference, and shader cache tag logic (`GrMtlPipelineState.mm`,
//! `GrMtlPipelineStateBuilder.mm`).

use crate::uniform_handler::LAST_UNIFORM_BINDING;

/// Four-byte tags for persistent shader cache entries (`GrMtlPipelineStateBuilder.mm`).
pub const FOURCC_MSL: u32 = ((b'M' as u32) << 24)
    | ((b'S' as u32) << 16)
    | ((b'L' as u32) << 8)
    | (b' ' as u32);
pub const FOURCC_SKSL: u32 = ((b'S' as u32) << 24)
    | ((b'K' as u32) << 16)
    | ((b'S' as u32) << 8)
    | (b'L' as u32);

/// Classified persistent cache shader tag.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderCacheTag {
    Unknown = 0,
    Msl = 1,
    Sksl = 2,
}

pub const fn classify_shader_cache_tag(tag: u32) -> ShaderCacheTag {
    match tag {
        FOURCC_MSL => ShaderCacheTag::Msl,
        FOURCC_SKSL => ShaderCacheTag::Sksl,
        _ => ShaderCacheTag::Unknown,
    }
}

/// Mirrors `GrVertexAttribType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrVertexAttribType {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Half = 4,
    Half2 = 5,
    Half4 = 6,
    Int2 = 7,
    Int3 = 8,
    Int4 = 9,
    Byte = 10,
    Byte2 = 11,
    Byte4 = 12,
    UByte = 13,
    UByte2 = 14,
    UByte4 = 15,
    UByteNorm = 16,
    UByte4Norm = 17,
    Short2 = 18,
    Short4 = 19,
    UShort2 = 20,
    UShort2Norm = 21,
    Int = 22,
    UInt = 23,
    UShortNorm = 24,
    UShort4Norm = 25,
}

pub const GR_VERTEX_ATTRIB_TYPE_COUNT: usize = 26;

impl GrVertexAttribType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Half),
            5 => Some(Self::Half2),
            6 => Some(Self::Half4),
            7 => Some(Self::Int2),
            8 => Some(Self::Int3),
            9 => Some(Self::Int4),
            10 => Some(Self::Byte),
            11 => Some(Self::Byte2),
            12 => Some(Self::Byte4),
            13 => Some(Self::UByte),
            14 => Some(Self::UByte2),
            15 => Some(Self::UByte4),
            16 => Some(Self::UByteNorm),
            17 => Some(Self::UByte4Norm),
            18 => Some(Self::Short2),
            19 => Some(Self::Short4),
            20 => Some(Self::UShort2),
            21 => Some(Self::UShort2Norm),
            22 => Some(Self::Int),
            23 => Some(Self::UInt),
            24 => Some(Self::UShortNorm),
            25 => Some(Self::UShort4Norm),
            _ => None,
        }
    }
}

/// Logical Metal vertex formats used by Ganesh Metal (`MTLVertexFormat`).
/// Values match Apple's `<Metal/MTLVertexDescriptor.h>` ABI.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlVertexFormat {
    Invalid = 0,
    UChar2 = 1,
    UChar4 = 3,
    Char2 = 4,
    Char4 = 6,
    UChar4Normalized = 9,
    UShort2 = 13,
    Short2 = 16,
    Short4 = 18,
    UShort2Normalized = 19,
    UShort4Normalized = 21,
    Half2 = 25,
    Half4 = 27,
    Float = 28,
    Float2 = 29,
    Float3 = 30,
    Float4 = 31,
    Int = 32,
    Int2 = 33,
    Int3 = 34,
    Int4 = 35,
    UInt = 36,
    UChar = 45,
    Char = 46,
    UCharNormalized = 47,
    UShortNormalized = 51,
    Half = 53,
}

/// Maps `GrVertexAttribType` to `MtlVertexFormat`, honoring the macOS 10.13 / iOS 11.0
/// availability gate from `attribute_type_to_mtlformat` in `GrMtlPipelineStateBuilder.mm`.
pub const fn attribute_type_to_mtl_format(
    ty: GrVertexAttribType,
    avail_macos_10_13_ios_11: bool,
) -> MtlVertexFormat {
    match ty {
        GrVertexAttribType::Float => MtlVertexFormat::Float,
        GrVertexAttribType::Float2 => MtlVertexFormat::Float2,
        GrVertexAttribType::Float3 => MtlVertexFormat::Float3,
        GrVertexAttribType::Float4 => MtlVertexFormat::Float4,
        GrVertexAttribType::Half => {
            if avail_macos_10_13_ios_11 {
                MtlVertexFormat::Half
            } else {
                MtlVertexFormat::Invalid
            }
        }
        GrVertexAttribType::Half2 => MtlVertexFormat::Half2,
        GrVertexAttribType::Half4 => MtlVertexFormat::Half4,
        GrVertexAttribType::Int2 => MtlVertexFormat::Int2,
        GrVertexAttribType::Int3 => MtlVertexFormat::Int3,
        GrVertexAttribType::Int4 => MtlVertexFormat::Int4,
        GrVertexAttribType::Byte => {
            if avail_macos_10_13_ios_11 {
                MtlVertexFormat::Char
            } else {
                MtlVertexFormat::Invalid
            }
        }
        GrVertexAttribType::Byte2 => MtlVertexFormat::Char2,
        GrVertexAttribType::Byte4 => MtlVertexFormat::Char4,
        GrVertexAttribType::UByte => {
            if avail_macos_10_13_ios_11 {
                MtlVertexFormat::UChar
            } else {
                MtlVertexFormat::Invalid
            }
        }
        GrVertexAttribType::UByte2 => MtlVertexFormat::UChar2,
        GrVertexAttribType::UByte4 => MtlVertexFormat::UChar4,
        GrVertexAttribType::UByteNorm => {
            if avail_macos_10_13_ios_11 {
                MtlVertexFormat::UCharNormalized
            } else {
                MtlVertexFormat::Invalid
            }
        }
        GrVertexAttribType::UByte4Norm => MtlVertexFormat::UChar4Normalized,
        GrVertexAttribType::Short2 => MtlVertexFormat::Short2,
        GrVertexAttribType::Short4 => MtlVertexFormat::Short4,
        GrVertexAttribType::UShort2 => MtlVertexFormat::UShort2,
        GrVertexAttribType::UShort2Norm => MtlVertexFormat::UShort2Normalized,
        GrVertexAttribType::Int => MtlVertexFormat::Int,
        GrVertexAttribType::UInt => MtlVertexFormat::UInt,
        GrVertexAttribType::UShortNorm => {
            if avail_macos_10_13_ios_11 {
                MtlVertexFormat::UShortNormalized
            } else {
                MtlVertexFormat::Invalid
            }
        }
        GrVertexAttribType::UShort4Norm => MtlVertexFormat::UShort4Normalized,
    }
}

/// Vertex and instance buffer binding indices assigned after uniform buffers.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexBindingPlan {
    pub vertex_binding: u32,
    pub instance_binding: u32,
}

/// Computes Metal vertex and instance buffer binding indices.
/// Mirrors `create_vertex_descriptor` in `GrMtlPipelineStateBuilder.mm`.
pub const fn plan_vertex_bindings(
    has_vertex_attributes: bool,
    has_instance_attributes: bool,
) -> VertexBindingPlan {
    let mut vertex_binding = 0u32;
    let mut instance_binding = 0u32;
    let mut next_binding = (LAST_UNIFORM_BINDING + 1) as u32;
    if has_vertex_attributes {
        vertex_binding = next_binding;
        next_binding += 1;
    }
    if has_instance_attributes {
        instance_binding = next_binding;
    }
    VertexBindingPlan {
        vertex_binding,
        instance_binding,
    }
}

/// Mirrors `skgpu::BlendCoeff` in `src/gpu/Blend.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrBlendCoeff {
    Zero = 0,
    One = 1,
    SC = 2,
    ISC = 3,
    DC = 4,
    IDC = 5,
    SA = 6,
    ISA = 7,
    DA = 8,
    IDA = 9,
    ConstC = 10,
    IConstC = 11,
    S2C = 12,
    IS2C = 13,
    S2A = 14,
    IS2A = 15,
    Illegal = 16,
}

impl GrBlendCoeff {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Zero),
            1 => Some(Self::One),
            2 => Some(Self::SC),
            3 => Some(Self::ISC),
            4 => Some(Self::DC),
            5 => Some(Self::IDC),
            6 => Some(Self::SA),
            7 => Some(Self::ISA),
            8 => Some(Self::DA),
            9 => Some(Self::IDA),
            10 => Some(Self::ConstC),
            11 => Some(Self::IConstC),
            12 => Some(Self::S2C),
            13 => Some(Self::IS2C),
            14 => Some(Self::S2A),
            15 => Some(Self::IS2A),
            16 => Some(Self::Illegal),
            _ => None,
        }
    }

    pub const fn refs_constant(self) -> bool {
        matches!(self, Self::ConstC | Self::IConstC)
    }
}

/// Mirrors `skgpu::BlendEquation` in `src/gpu/Blend.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrBlendEquation {
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
    FirstAdvanced = 3,
}

impl GrBlendEquation {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Add),
            1 => Some(Self::Subtract),
            2 => Some(Self::ReverseSubtract),
            3..=17 => Some(Self::FirstAdvanced),
            _ => None,
        }
    }
}

/// Apple `MTLBlendFactor` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlBlendFactor {
    Zero = 0,
    One = 1,
    SourceColor = 2,
    OneMinusSourceColor = 3,
    SourceAlpha = 4,
    OneMinusSourceAlpha = 5,
    DestinationColor = 6,
    OneMinusDestinationColor = 7,
    DestinationAlpha = 8,
    OneMinusDestinationAlpha = 9,
    BlendColor = 11,
    OneMinusBlendColor = 12,
    Source1Color = 15,
    OneMinusSource1Color = 16,
    Source1Alpha = 17,
    OneMinusSource1Alpha = 18,
}

/// Apple `MTLBlendOperation` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlBlendOperation {
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
}

/// Maps `skgpu::BlendCoeff` to `MTLBlendFactor`.
/// Mirrors `blend_coeff_to_mtl_blend` in `GrMtlPipelineStateBuilder.mm`.
pub const fn blend_coeff_to_mtl(
    coeff: GrBlendCoeff,
    avail_macos_10_12_ios_11: bool,
) -> MtlBlendFactor {
    match coeff {
        GrBlendCoeff::Zero => MtlBlendFactor::Zero,
        GrBlendCoeff::One => MtlBlendFactor::One,
        GrBlendCoeff::SC => MtlBlendFactor::SourceColor,
        GrBlendCoeff::ISC => MtlBlendFactor::OneMinusSourceColor,
        GrBlendCoeff::DC => MtlBlendFactor::DestinationColor,
        GrBlendCoeff::IDC => MtlBlendFactor::OneMinusDestinationColor,
        GrBlendCoeff::SA => MtlBlendFactor::SourceAlpha,
        GrBlendCoeff::ISA => MtlBlendFactor::OneMinusSourceAlpha,
        GrBlendCoeff::DA => MtlBlendFactor::DestinationAlpha,
        GrBlendCoeff::IDA => MtlBlendFactor::OneMinusDestinationAlpha,
        GrBlendCoeff::ConstC => MtlBlendFactor::BlendColor,
        GrBlendCoeff::IConstC => MtlBlendFactor::OneMinusBlendColor,
        GrBlendCoeff::S2C => {
            if avail_macos_10_12_ios_11 {
                MtlBlendFactor::Source1Color
            } else {
                MtlBlendFactor::Zero
            }
        }
        GrBlendCoeff::IS2C => {
            if avail_macos_10_12_ios_11 {
                MtlBlendFactor::OneMinusSource1Color
            } else {
                MtlBlendFactor::Zero
            }
        }
        GrBlendCoeff::S2A => {
            if avail_macos_10_12_ios_11 {
                MtlBlendFactor::Source1Alpha
            } else {
                MtlBlendFactor::Zero
            }
        }
        GrBlendCoeff::IS2A => {
            if avail_macos_10_12_ios_11 {
                MtlBlendFactor::OneMinusSource1Alpha
            } else {
                MtlBlendFactor::Zero
            }
        }
        GrBlendCoeff::Illegal => MtlBlendFactor::Zero,
    }
}

/// Maps basic `skgpu::BlendEquation` to `MTLBlendOperation`.
/// Mirrors `blend_equation_to_mtl_blend_op` in `GrMtlPipelineStateBuilder.mm`.
pub const fn blend_equation_to_mtl(eq: GrBlendEquation) -> Option<MtlBlendOperation> {
    match eq {
        GrBlendEquation::Add => Some(MtlBlendOperation::Add),
        GrBlendEquation::Subtract => Some(MtlBlendOperation::Subtract),
        GrBlendEquation::ReverseSubtract => Some(MtlBlendOperation::ReverseSubtract),
        GrBlendEquation::FirstAdvanced => None,
    }
}

/// Mirrors `skgpu::BlendShouldDisable`.
pub const fn blend_should_disable(
    eq: GrBlendEquation,
    src_coeff: GrBlendCoeff,
    dst_coeff: GrBlendCoeff,
) -> bool {
    matches!(eq, GrBlendEquation::Add)
        && matches!(src_coeff, GrBlendCoeff::One)
        && matches!(dst_coeff, GrBlendCoeff::Zero)
}

/// Planned color attachment descriptor for `MTLRenderPipelineColorAttachmentDescriptor`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ColorAttachmentPlan {
    pub pixel_format: u32,
    pub blending_enabled: bool,
    pub source_rgb_blend_factor: MtlBlendFactor,
    pub destination_rgb_blend_factor: MtlBlendFactor,
    pub rgb_blend_operation: MtlBlendOperation,
    pub source_alpha_blend_factor: MtlBlendFactor,
    pub destination_alpha_blend_factor: MtlBlendFactor,
    pub alpha_blend_operation: MtlBlendOperation,
    pub writes_color: bool,
}

/// Plans `MTLRenderPipelineColorAttachmentDescriptor` matching `create_color_attachment`.
pub const fn plan_color_attachment(
    pixel_format: u32,
    equation: GrBlendEquation,
    src_coeff: GrBlendCoeff,
    dst_coeff: GrBlendCoeff,
    writes_color: bool,
    avail_macos_10_12_ios_11: bool,
) -> ColorAttachmentPlan {
    let blending_enabled = !blend_should_disable(equation, src_coeff, dst_coeff);
    if blending_enabled {
        let src = blend_coeff_to_mtl(src_coeff, avail_macos_10_12_ios_11);
        let dst = blend_coeff_to_mtl(dst_coeff, avail_macos_10_12_ios_11);
        let op = match blend_equation_to_mtl(equation) {
            Some(op) => op,
            None => MtlBlendOperation::Add,
        };
        ColorAttachmentPlan {
            pixel_format,
            blending_enabled: true,
            source_rgb_blend_factor: src,
            destination_rgb_blend_factor: dst,
            rgb_blend_operation: op,
            source_alpha_blend_factor: src,
            destination_alpha_blend_factor: dst,
            alpha_blend_operation: op,
            writes_color,
        }
    } else {
        ColorAttachmentPlan {
            pixel_format,
            blending_enabled: false,
            source_rgb_blend_factor: MtlBlendFactor::One,
            destination_rgb_blend_factor: MtlBlendFactor::Zero,
            rgb_blend_operation: MtlBlendOperation::Add,
            source_alpha_blend_factor: MtlBlendFactor::One,
            destination_alpha_blend_factor: MtlBlendFactor::Zero,
            alpha_blend_operation: MtlBlendOperation::Add,
            writes_color,
        }
    }
}

/// Computes the byte prefix length before the first `'\n'` in a program description
/// for `MTLRenderPipelineDescriptor.label`. Mirrors `GrMtlPipelineStateBuilder::finalize`.
pub fn debug_label_prefix_len(description: &str) -> usize {
    match description.find('\n') {
        Some(idx) => idx,
        None => description.len(),
    }
}

/// Computed `MTLScissorRect` parameters (`GrMtlPipelineState::SetDynamicScissorRectState`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScissorRectPlan {
    pub x: u64,
    pub y: u64,
    pub width: u64,
    pub height: u64,
}

/// Clamps `scissor` to `(0, 0, rt_width, rt_height)` and flips Y for bottom-left origin.
/// Mirrors `GrMtlPipelineState::SetDynamicScissorRectState`.
pub fn compute_dynamic_scissor_rect(
    rt_width: i32,
    rt_height: i32,
    is_top_left: bool,
    scissor_left: i32,
    scissor_top: i32,
    scissor_right: i32,
    scissor_bottom: i32,
) -> ScissorRectPlan {
    let left = scissor_left.max(0);
    let top = scissor_top.max(0);
    let right = scissor_right.min(rt_width);
    let bottom = scissor_bottom.min(rt_height);

    let (l, t, r, b) = if left < right && top < bottom {
        (left, top, right, bottom)
    } else {
        (0, 0, 0, 0)
    };

    let y = if is_top_left {
        t
    } else {
        rt_height - b
    };

    ScissorRectPlan {
        x: l.max(0) as u64,
        y: y.max(0) as u64,
        width: (r - l).max(0) as u64,
        height: (b - t).max(0) as u64,
    }
}

/// Render target state tracking for `GrMtlPipelineState::setRenderTargetState`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RtStateUpdatePlan {
    pub needs_update: bool,
    pub flip_rt_adjust: bool,
    pub flip_rt_flip: bool,
    pub rt_adjust: [f32; 4],
    pub rt_flip: [f32; 2],
}

/// Computes Metal RT-adjust and RT-flip uniform updates when RT dimensions or origin change.
/// Matches `SkSL::Compiler::GetRTAdjustVector` and `SkSL::Compiler::GetRTFlipVector` with
/// Metal's top-left framebuffer convention (`flip = (origin == kTopLeft)`).
pub fn plan_rt_state_update(
    prev_width: i32,
    prev_height: i32,
    prev_origin: i32,
    width: i32,
    height: i32,
    origin: i32, // 0 = kTopLeft, 1 = kBottomLeft
) -> RtStateUpdatePlan {
    if prev_origin == origin && prev_width == width && prev_height == height {
        return RtStateUpdatePlan {
            needs_update: false,
            flip_rt_adjust: false,
            flip_rt_flip: false,
            rt_adjust: [0.0; 4],
            rt_flip: [0.0; 2],
        };
    }

    let flip = origin == 0; // kTopLeft_GrSurfaceOrigin
    let inv_w = 2.0f32 / (width as f32);
    let inv_h = 2.0f32 / (height as f32);
    let rt_adjust = if flip {
        [inv_w, -1.0f32, -inv_h, 1.0f32]
    } else {
        [inv_w, -1.0f32, inv_h, -1.0f32]
    };
    // Note: framebuffer space has origin top left, so RTFlip uses `!flip`.
    let rt_flip = if !flip {
        [height as f32, -1.0f32]
    } else {
        [0.0f32, 1.0f32]
    };

    RtStateUpdatePlan {
        needs_update: true,
        flip_rt_adjust: flip,
        flip_rt_flip: !flip,
        rt_adjust,
        rt_flip,
    }
}

/// Stencil reference update action for `GrMtlPipelineState::setDepthStencilState`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StencilRefAction {
    None = 0,
    SingleSided = 1,
    TwoSided = 2,
    TwoSidedUnsupported = 3,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StencilRefPlan {
    pub action: StencilRefAction,
    pub front_ref: u32,
    pub back_ref: u32,
}

/// Plans stencil reference value binding matching `GrMtlPipelineState::setDepthStencilState`.
pub const fn plan_stencil_reference(
    is_disabled: bool,
    is_two_sided: bool,
    avail_two_sided: bool,
    single_ref: u32,
    front_ref: u32,
    back_ref: u32,
) -> StencilRefPlan {
    if is_disabled {
        return StencilRefPlan {
            action: StencilRefAction::None,
            front_ref: 0,
            back_ref: 0,
        };
    }
    if is_two_sided {
        if avail_two_sided {
            StencilRefPlan {
                action: StencilRefAction::TwoSided,
                front_ref,
                back_ref,
            }
        } else {
            StencilRefPlan {
                action: StencilRefAction::TwoSidedUnsupported,
                front_ref: 0,
                back_ref: 0,
            }
        }
    } else {
        StencilRefPlan {
            action: StencilRefAction::SingleSided,
            front_ref: single_ref,
            back_ref: single_ref,
        }
    }
}

/// Checks whether a pipeline's bound fragment textures do not alias an attachment's
/// texture or resolveTexture (`GrMtlPipelineState::doesntSampleAttachment`).
pub fn doesnt_sample_attachment(
    attachment_tex_id: u64,
    attachment_resolve_tex_id: u64,
    bound_texture_ids: &[u64],
) -> bool {
    for &bound in bound_texture_ids {
        if attachment_tex_id == bound || attachment_resolve_tex_id == bound {
            return false;
        }
    }
    true
}

/// Returns whether blend constants need to be set on the encoder.
pub const fn should_set_blend_constants(src_coeff: GrBlendCoeff, dst_coeff: GrBlendCoeff) -> bool {
    src_coeff.refs_constant() || dst_coeff.refs_constant()
}
