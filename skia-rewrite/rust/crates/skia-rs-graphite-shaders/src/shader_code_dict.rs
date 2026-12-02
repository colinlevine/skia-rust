//! Safe Rust port of `src/gpu/graphite/ShaderCodeDictionary.cpp`.
//!
//! Provides:
//! - Complete built-in `ShaderSnippetDesc` table (all 87 built-in code snippets).
//! - Runtime effect uniform type mapping (`UniformTypeToSkSLType`).
//! - Thread-safe `ShaderCodeDictionaryState` (PaintParamsKey <-> UniquePaintParamsID,
//!   Skia known runtime effects, user-defined known runtime effects, unknown runtime effects,
//!   and SkMeshSpecification snippet registration & deduplication).
//! - Exact SkSL expression and preamble generation for `ShaderNode` (`GenerateSolidColorPreamble`,
//!   `GenerateCoordManipulationPreamble`, `GenerateComposePreamble`, `generateDefaultPreamble`,
//!   `invokeAndAssign`, `getExpressionVaryingName`).

use std::collections::HashMap;

use skia_rs_color::blend_mode::{self as color_bm, BlendMode as ColorBlendMode};
use skia_rs_gpu_shared::blend::{blend_func_name, BlendMode};
use skia_rs_sksl_core::type_shared::SkSLType;

use crate::types::{
    is_skia_known_runtime_effect, is_user_defined_runtime_effect,
    is_viable_user_defined_known_runtime_effect, known_rte_name, snippet_flags,
    BuiltInCodeSnippetID, Interpolation, Layout, LiftableExpressionType, UniformOffsetCalculator,
    UniformSpec, BUILTIN_CODE_SNIPPET_ID_COUNT, FIXED_BLEND_ID_OFFSET, SKIA_KNOWN_RTE_START,
    STABLE_KEY_COUNT, UNKNOWN_RTE_ID_START, USER_DEFINED_KNOWN_RTE_RESERVED_CNT,
    USER_DEFINED_KNOWN_RTE_START,
};

/// Preamble generator strategy for a `ShaderSnippet`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PreambleKind {
    Default = 0,
    SolidColor = 1,
    CoordManipulation = 2,
    Compose = 3,
    RuntimeShader = 4,
    Noop = 5,
}

/// Liftable expression generator kind for a `ShaderSnippet`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LiftableExprKind {
    None = 0,
    SolidColor = 1,
    LocalMatrix = 2,
    CoordNormalize = 3,
}

/// Pure-Rust description of a `skgpu::graphite::ShaderSnippet`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderSnippetDesc {
    pub name: String,
    pub static_function_name: Option<String>,
    pub requirement_flags: u32,
    pub uniform_struct_name: Option<String>,
    pub required_alignment: i32,
    pub uniforms: Vec<UniformSpec>,
    pub textures_and_samplers: Vec<String>,
    pub num_children: i32,
    pub preamble_kind: PreambleKind,
    pub liftable_expr_kind: LiftableExprKind,
    pub liftable_expr_type: LiftableExpressionType,
    pub liftable_expr_interpolation: Interpolation,
}

impl ShaderSnippetDesc {
    pub fn new(
        name: impl Into<String>,
        static_fn: Option<&str>,
        requirement_flags: u32,
        uniforms: Vec<UniformSpec>,
    ) -> Self {
        Self {
            name: name.into(),
            static_function_name: static_fn.map(|s| s.to_string()),
            requirement_flags,
            uniform_struct_name: None,
            required_alignment: -1,
            uniforms,
            textures_and_samplers: Vec::new(),
            num_children: 0,
            preamble_kind: PreambleKind::Default,
            liftable_expr_kind: LiftableExprKind::None,
            liftable_expr_type: LiftableExpressionType::None,
            liftable_expr_interpolation: Interpolation::Perspective,
        }
    }

    pub fn needs_local_coords(&self) -> bool {
        (self.requirement_flags & snippet_flags::LOCAL_COORDS) != 0
    }

    pub fn needs_prior_stage_output(&self) -> bool {
        (self.requirement_flags & snippet_flags::PRIOR_STAGE_OUTPUT) != 0
    }

    pub fn needs_blender_dst_color(&self) -> bool {
        (self.requirement_flags & snippet_flags::BLENDER_DST_COLOR) != 0
    }

    pub fn stores_sampler_desc_data(&self) -> bool {
        (self.requirement_flags & snippet_flags::STORES_SAMPLER_DESC_DATA) != 0
    }
}

/// `ShaderSnippet::Args` in pure Rust.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetArgs {
    pub prior_stage_output: String,
    pub blender_dst_color: String,
    pub frag_coord: String,
}

impl Default for SnippetArgs {
    fn default() -> Self {
        Self {
            prior_stage_output: "inColor".to_string(),
            blender_dst_color: "destColor".to_string(),
            frag_coord: "pos".to_string(),
        }
    }
}

/// Runtime effect uniform type discriminants matching `SkRuntimeEffect::Uniform::Type`.
pub const RTE_UNIFORM_FLOAT: i32 = 0;
pub const RTE_UNIFORM_FLOAT2: i32 = 1;
pub const RTE_UNIFORM_FLOAT3: i32 = 2;
pub const RTE_UNIFORM_FLOAT4: i32 = 3;
pub const RTE_UNIFORM_FLOAT2X2: i32 = 4;
pub const RTE_UNIFORM_FLOAT3X3: i32 = 5;
pub const RTE_UNIFORM_FLOAT4X4: i32 = 6;
pub const RTE_UNIFORM_INT: i32 = 7;
pub const RTE_UNIFORM_INT2: i32 = 8;
pub const RTE_UNIFORM_INT3: i32 = 9;
pub const RTE_UNIFORM_INT4: i32 = 10;

pub const RTE_UNIFORM_HALF_PRECISION_FLAG: u32 = 0x10;
pub const RTE_UNIFORM_ARRAY_FLAG: u32 = 0x1;

/// Exact port of `ShaderCodeDictionary::UniformTypeToSkSLType`.
pub const fn uniform_type_to_sksl_type(raw_type: i32, flags: u32) -> SkSLType {
    let half = (flags & RTE_UNIFORM_HALF_PRECISION_FLAG) != 0;
    if half {
        match raw_type {
            RTE_UNIFORM_FLOAT => SkSLType::Half,
            RTE_UNIFORM_FLOAT2 => SkSLType::Half2,
            RTE_UNIFORM_FLOAT3 => SkSLType::Half3,
            RTE_UNIFORM_FLOAT4 => SkSLType::Half4,
            RTE_UNIFORM_FLOAT2X2 => SkSLType::Half2x2,
            RTE_UNIFORM_FLOAT3X3 => SkSLType::Half3x3,
            RTE_UNIFORM_FLOAT4X4 => SkSLType::Half4x4,
            RTE_UNIFORM_INT => SkSLType::Int,
            RTE_UNIFORM_INT2 => SkSLType::Int2,
            RTE_UNIFORM_INT3 => SkSLType::Int3,
            RTE_UNIFORM_INT4 => SkSLType::Int4,
            _ => SkSLType::Void,
        }
    } else {
        match raw_type {
            RTE_UNIFORM_FLOAT => SkSLType::Float,
            RTE_UNIFORM_FLOAT2 => SkSLType::Float2,
            RTE_UNIFORM_FLOAT3 => SkSLType::Float3,
            RTE_UNIFORM_FLOAT4 => SkSLType::Float4,
            RTE_UNIFORM_FLOAT2X2 => SkSLType::Float2x2,
            RTE_UNIFORM_FLOAT3X3 => SkSLType::Float3x3,
            RTE_UNIFORM_FLOAT4X4 => SkSLType::Float4x4,
            RTE_UNIFORM_INT => SkSLType::Int,
            RTE_UNIFORM_INT2 => SkSLType::Int2,
            RTE_UNIFORM_INT3 => SkSLType::Int3,
            RTE_UNIFORM_INT4 => SkSLType::Int4,
            _ => SkSLType::Void,
        }
    }
}

/// Computes the `SnippetRequirementFlags` for a runtime effect (`convertRuntimeEffect`).
pub const fn runtime_effect_requirement_flags(
    allow_shader: bool,
    allow_color_filter: bool,
    allow_blender: bool,
    all_children_passthrough: bool,
) -> u32 {
    let mut flags = snippet_flags::NONE;
    if allow_shader {
        flags |= snippet_flags::LOCAL_COORDS;
        if all_children_passthrough {
            flags |= snippet_flags::PASSTHROUGH_LOCAL_COORDS;
        }
    } else if allow_color_filter {
        flags |= snippet_flags::PRIOR_STAGE_OUTPUT;
    } else if allow_blender {
        flags |= snippet_flags::PRIOR_STAGE_OUTPUT | snippet_flags::BLENDER_DST_COLOR;
    }
    flags
}

fn u(name: &str, ty: SkSLType) -> UniformSpec {
    UniformSpec::new(name, ty, 0)
}

fn u_arr(name: &str, ty: SkSLType, count: i32) -> UniformSpec {
    UniformSpec::new(name, ty, count)
}

/// Builds the complete built-in `ShaderSnippetDesc` table matching `ShaderCodeDictionary::ShaderCodeDictionary`.
pub fn build_builtin_snippets(layout: Layout, legacy_linear_inset: bool) -> Vec<ShaderSnippetDesc> {
    let mut table: Vec<Option<ShaderSnippetDesc>> = vec![None; BUILTIN_CODE_SNIPPET_ID_COUNT];
    let inset_suffix = if legacy_linear_inset { "_legacy_inset" } else { "" };

    let mut set = |id: BuiltInCodeSnippetID, desc: ShaderSnippetDesc| {
        table[id as usize] = Some(desc);
    };

    set(
        BuiltInCodeSnippetID::Error,
        ShaderSnippetDesc::new("Error", Some("sk_error"), snippet_flags::NONE, vec![]),
    );
    set(
        BuiltInCodeSnippetID::PriorOutput,
        ShaderSnippetDesc::new(
            "Passthrough",
            Some("sk_passthrough"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "SolidColor",
            None,
            snippet_flags::NONE,
            vec![u("color", SkSLType::Float4)],
        );
        s.preamble_kind = PreambleKind::SolidColor;
        s.liftable_expr_kind = LiftableExprKind::SolidColor;
        s.liftable_expr_type = LiftableExpressionType::PriorStageOutput;
        s.liftable_expr_interpolation = Interpolation::Linear;
        set(BuiltInCodeSnippetID::SolidColorShader, s);
    }
    set(
        BuiltInCodeSnippetID::RGBPaintColor,
        ShaderSnippetDesc::new(
            "RGBPaintColor",
            Some("sk_rgb_opaque"),
            snippet_flags::NONE,
            vec![UniformSpec::paint_color()],
        ),
    );
    set(
        BuiltInCodeSnippetID::AlphaOnlyPaintColor,
        ShaderSnippetDesc::new(
            "AlphaOnlyPaintColor",
            Some("sk_alpha_only"),
            snippet_flags::NONE,
            vec![UniformSpec::paint_color()],
        ),
    );

    // Linear gradients
    set(
        BuiltInCodeSnippetID::LinearGradientShader4,
        ShaderSnippetDesc::new(
            "LinearGradient4",
            Some("sk_linear_grad_4_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 4),
                u("offsets", SkSLType::Float4),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::LinearGradientShader8,
        ShaderSnippetDesc::new(
            "LinearGradient8",
            Some("sk_linear_grad_8_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 8),
                u_arr("offsets", SkSLType::Float4, 2),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "LinearGradientTexture",
            Some("sk_linear_grad_tex_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("numStops", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec!["colorAndOffsetSampler".to_string()];
        set(BuiltInCodeSnippetID::LinearGradientShaderTexture, s);
    }
    set(
        BuiltInCodeSnippetID::LinearGradientShaderBuffer,
        ShaderSnippetDesc::new(
            "LinearGradientBuffer",
            Some("sk_linear_grad_buf_shader"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORAGE_BUFFER,
            vec![
                u("numStops", SkSLType::Int),
                u("bufferOffset", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );

    // Radial gradients
    set(
        BuiltInCodeSnippetID::RadialGradientShader4,
        ShaderSnippetDesc::new(
            "RadialGradient4",
            Some("sk_radial_grad_4_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 4),
                u("offsets", SkSLType::Float4),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::RadialGradientShader8,
        ShaderSnippetDesc::new(
            "RadialGradient8",
            Some("sk_radial_grad_8_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 8),
                u_arr("offsets", SkSLType::Float4, 2),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "RadialGradientTexture",
            Some("sk_radial_grad_tex_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("numStops", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec!["colorAndOffsetSampler".to_string()];
        set(BuiltInCodeSnippetID::RadialGradientShaderTexture, s);
    }
    set(
        BuiltInCodeSnippetID::RadialGradientShaderBuffer,
        ShaderSnippetDesc::new(
            "RadialGradientBuffer",
            Some("sk_radial_grad_buf_shader"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORAGE_BUFFER,
            vec![
                u("numStops", SkSLType::Int),
                u("bufferOffset", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );

    // Sweep gradients
    set(
        BuiltInCodeSnippetID::SweepGradientShader4,
        ShaderSnippetDesc::new(
            "SweepGradient4",
            Some("sk_sweep_grad_4_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 4),
                u("offsets", SkSLType::Float4),
                u("bias", SkSLType::Float),
                u("scale", SkSLType::Float),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::SweepGradientShader8,
        ShaderSnippetDesc::new(
            "SweepGradient8",
            Some("sk_sweep_grad_8_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 8),
                u_arr("offsets", SkSLType::Float4, 2),
                u("bias", SkSLType::Float),
                u("scale", SkSLType::Float),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "SweepGradientTexture",
            Some("sk_sweep_grad_tex_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("bias", SkSLType::Float),
                u("scale", SkSLType::Float),
                u("numStops", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec!["colorAndOffsetSampler".to_string()];
        set(BuiltInCodeSnippetID::SweepGradientShaderTexture, s);
    }
    set(
        BuiltInCodeSnippetID::SweepGradientShaderBuffer,
        ShaderSnippetDesc::new(
            "SweepGradientBuffer",
            Some("sk_sweep_grad_buf_shader"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORAGE_BUFFER,
            vec![
                u("bias", SkSLType::Float),
                u("scale", SkSLType::Float),
                u("numStops", SkSLType::Int),
                u("bufferOffset", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );

    // Conical gradients
    set(
        BuiltInCodeSnippetID::ConicalGradientShader4,
        ShaderSnippetDesc::new(
            "ConicalGradient4",
            Some("sk_conical_grad_4_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 4),
                u("offsets", SkSLType::Float4),
                u("radius0", SkSLType::Float),
                u("dRadius", SkSLType::Float),
                u("a", SkSLType::Float),
                u("invA", SkSLType::Float),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::ConicalGradientShader8,
        ShaderSnippetDesc::new(
            "ConicalGradient8",
            Some("sk_conical_grad_8_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u_arr("colors", SkSLType::Float4, 8),
                u_arr("offsets", SkSLType::Float4, 2),
                u("radius0", SkSLType::Float),
                u("dRadius", SkSLType::Float),
                u("a", SkSLType::Float),
                u("invA", SkSLType::Float),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "ConicalGradientTexture",
            Some("sk_conical_grad_tex_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("radius0", SkSLType::Float),
                u("dRadius", SkSLType::Float),
                u("a", SkSLType::Float),
                u("invA", SkSLType::Float),
                u("numStops", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec!["colorAndOffsetSampler".to_string()];
        set(BuiltInCodeSnippetID::ConicalGradientShaderTexture, s);
    }
    set(
        BuiltInCodeSnippetID::ConicalGradientShaderBuffer,
        ShaderSnippetDesc::new(
            "ConicalGradientBuffer",
            Some("sk_conical_grad_buf_shader"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORAGE_BUFFER,
            vec![
                u("radius0", SkSLType::Float),
                u("dRadius", SkSLType::Float),
                u("a", SkSLType::Float),
                u("invA", SkSLType::Float),
                u("numStops", SkSLType::Int),
                u("bufferOffset", SkSLType::Int),
                u("tilemode", SkSLType::Int),
                u("colorSpace", SkSLType::Int),
                u("doUnPremul", SkSLType::Int),
            ],
        ),
    );

    // LocalMatrix
    {
        let mut s = ShaderSnippetDesc::new(
            "LocalMatrix",
            None,
            snippet_flags::NONE,
            vec![
                u("upper2x2", SkSLType::Float4),
                u("translation", SkSLType::Float2),
            ],
        );
        s.preamble_kind = PreambleKind::CoordManipulation;
        s.num_children = 1;
        s.liftable_expr_kind = LiftableExprKind::LocalMatrix;
        s.liftable_expr_type = LiftableExpressionType::LocalCoords;
        set(BuiltInCodeSnippetID::LocalMatrixShader, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "LocalMatrixShaderPersp",
            None,
            snippet_flags::NONE,
            vec![u("localMatrix", SkSLType::Float3x3)],
        );
        s.preamble_kind = PreambleKind::CoordManipulation;
        s.num_children = 1;
        set(BuiltInCodeSnippetID::LocalMatrixShaderPersp, s);
    }

    // Image shaders
    {
        let fn_name = format!("sk_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "Image",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORES_SAMPLER_DESC_DATA,
            vec![
                u("invImgSize", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("tilemodeX", SkSLType::Int),
                u("tilemodeY", SkSLType::Int),
                u("filterMode", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec!["image".to_string()];
        set(BuiltInCodeSnippetID::ImageShader, s);
    }
    {
        let fn_name = format!("sk_cubic_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "CubicImage",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORES_SAMPLER_DESC_DATA,
            vec![
                u("invImgSize", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("tilemodeX", SkSLType::Int),
                u("tilemodeY", SkSLType::Int),
                u("cubicCoeffs", SkSLType::Half4x4),
            ],
        );
        s.textures_and_samplers = vec!["image".to_string()];
        set(BuiltInCodeSnippetID::CubicImageShader, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "HardwareImage",
            Some("sk_hw_image_shader"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORES_SAMPLER_DESC_DATA,
            vec![],
        );
        s.textures_and_samplers = vec!["image".to_string()];
        set(BuiltInCodeSnippetID::HWImageShader, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "ImageShaderClamp",
            Some("sk_image_shader_clamp"),
            snippet_flags::LOCAL_COORDS | snippet_flags::STORES_SAMPLER_DESC_DATA,
            vec![
                u("invImgSize", SkSLType::Float2),
                u("subsetInsetClamp", SkSLType::Float4),
            ],
        );
        s.textures_and_samplers = vec!["image".to_string()];
        set(BuiltInCodeSnippetID::ImageShaderClamp, s);
    }

    // YUV Image shaders
    let yuv_samplers = || {
        vec![
            "samplerY".to_string(),
            "samplerU".to_string(),
            "samplerV".to_string(),
            "samplerA".to_string(),
        ]
    };
    {
        let fn_name = format!("sk_yuv_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "YUVImage",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("invImgSizeY", SkSLType::Float2),
                u("invImgSizeUV", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("linearFilterUVInset", SkSLType::Float2),
                u("tilemodeX", SkSLType::Int),
                u("tilemodeY", SkSLType::Int),
                u("filterModeY", SkSLType::Int),
                u("filterModeUV", SkSLType::Int),
                u("channelSelectY", SkSLType::Half4),
                u("channelSelectU", SkSLType::Half4),
                u("channelSelectV", SkSLType::Half4),
                u("channelSelectA", SkSLType::Half4),
                u("yuvToRGBMatrix", SkSLType::Half3x3),
                u("yuvToRGBTranslate", SkSLType::Half3),
            ],
        );
        s.textures_and_samplers = yuv_samplers();
        set(BuiltInCodeSnippetID::YUVImageShader, s);
    }
    {
        let fn_name = format!("sk_packed_yuv_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "PackedYUVImage",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("invImgSize", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("tilemodeX", SkSLType::Int),
                u("tilemodeY", SkSLType::Int),
                u("channelSelectY", SkSLType::Half4),
                u("channelSelectU", SkSLType::Half4),
                u("channelSelectV", SkSLType::Half4),
                u("yuvToRGBMatrix", SkSLType::Half3x3),
                u("yuvToRGBTranslate", SkSLType::Half3),
            ],
        );
        s.textures_and_samplers = vec!["samplerPlane".to_string()];
        set(BuiltInCodeSnippetID::PackedYUVImageShader, s);
    }
    {
        let fn_name = format!("sk_cubic_yuv_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "CubicYUVImage",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("invImgSizeY", SkSLType::Float2),
                u("invImgSizeUV", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("tilemodeX", SkSLType::Int),
                u("tilemodeY", SkSLType::Int),
                u("cubicCoeffs", SkSLType::Half4x4),
                u("channelSelectY", SkSLType::Half4),
                u("channelSelectU", SkSLType::Half4),
                u("channelSelectV", SkSLType::Half4),
                u("channelSelectA", SkSLType::Half4),
                u("yuvToRGBMatrix", SkSLType::Half3x3),
                u("yuvToRGBTranslate", SkSLType::Half3),
            ],
        );
        s.textures_and_samplers = yuv_samplers();
        set(BuiltInCodeSnippetID::CubicYUVImageShader, s);
    }
    {
        let fn_name = format!("sk_hw_yuv_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "HWYUVImage",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("invImgSizeY", SkSLType::Float2),
                u("invImgSizeUV", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("linearFilterUVInset", SkSLType::Float2),
                u("channelSelectY", SkSLType::Half4),
                u("channelSelectU", SkSLType::Half4),
                u("channelSelectV", SkSLType::Half4),
                u("channelSelectA", SkSLType::Half4),
                u("yuvToRGBMatrix", SkSLType::Half3x3),
                u("yuvToRGBTranslate", SkSLType::Half3),
            ],
        );
        s.textures_and_samplers = yuv_samplers();
        set(BuiltInCodeSnippetID::HWYUVImageShader, s);
    }
    {
        let fn_name = format!("sk_hw_yuv_no_swizzle_image_shader{}", inset_suffix);
        let mut s = ShaderSnippetDesc::new(
            "HWYUVImageNoSwizzle",
            Some(&fn_name),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("invImgSizeY", SkSLType::Float2),
                u("invImgSizeUV", SkSLType::Float2),
                u("subset", SkSLType::Float4),
                u("linearFilterUVInset", SkSLType::Float2),
                u("yuvToRGBMatrix", SkSLType::Half3x3),
                u("yuvToRGBXlateAlphaParams", SkSLType::Half4),
            ],
        );
        s.textures_and_samplers = yuv_samplers();
        set(BuiltInCodeSnippetID::HWYUVNoSwizzleImageShader, s);
    }

    // CoordNormalize & CoordClamp
    {
        let mut s = ShaderSnippetDesc::new(
            "CoordNormalize",
            None,
            snippet_flags::NONE,
            vec![u("invDimensions", SkSLType::Float2)],
        );
        s.preamble_kind = PreambleKind::CoordManipulation;
        s.num_children = 1;
        s.liftable_expr_kind = LiftableExprKind::CoordNormalize;
        s.liftable_expr_type = LiftableExpressionType::LocalCoords;
        set(BuiltInCodeSnippetID::CoordNormalizeShader, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "CoordClamp",
            None,
            snippet_flags::NONE,
            vec![u("subset", SkSLType::Float4)],
        );
        s.preamble_kind = PreambleKind::CoordManipulation;
        s.num_children = 1;
        set(BuiltInCodeSnippetID::CoordClampShader, s);
    }

    // Dither & PerlinNoise
    {
        let mut s = ShaderSnippetDesc::new(
            "Dither",
            Some("sk_dither"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("range", SkSLType::Half)],
        );
        s.textures_and_samplers = vec!["ditherLUT".to_string()];
        set(BuiltInCodeSnippetID::DitherShader, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "PerlinNoise",
            Some("sk_perlin_noise_shader"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("baseFrequency", SkSLType::Float2),
                u("stitchData", SkSLType::Float2),
                u("noiseType", SkSLType::Int),
                u("numOctaves", SkSLType::Int),
                u("stitching", SkSLType::Int),
            ],
        );
        s.textures_and_samplers = vec![
            "permutationsSampler".to_string(),
            "noiseSampler".to_string(),
        ];
        set(BuiltInCodeSnippetID::PerlinNoiseShader, s);
    }

    // Color filters
    set(
        BuiltInCodeSnippetID::MatrixColorFilter,
        ShaderSnippetDesc::new(
            "MatrixColorFilter",
            Some("sk_matrix_colorfilter"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![
                u("colorMatrix", SkSLType::Half4x4),
                u("colorTranslate", SkSLType::Half4),
                u("minMaxRGB", SkSLType::Half2),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::HSLMatrixColorFilter,
        ShaderSnippetDesc::new(
            "HSLMatrixColorFilter",
            Some("sk_hsl_matrix_colorfilter"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![
                u("colorMatrix", SkSLType::Half4x4),
                u("colorTranslate", SkSLType::Half4),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "TableColorFilter",
            Some("sk_table_colorfilter"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        );
        s.textures_and_samplers = vec!["table".to_string()];
        set(BuiltInCodeSnippetID::TableColorFilter, s);
    }
    set(
        BuiltInCodeSnippetID::GaussianColorFilter,
        ShaderSnippetDesc::new(
            "GaussianColorFilter",
            Some("sk_gaussian_colorfilter"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        ),
    );

    // CSXform stages
    set(
        BuiltInCodeSnippetID::CSXformAlphaOnly,
        ShaderSnippetDesc::new(
            "AlphaOnly",
            Some("sk_csxform_alphaonly"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("mode", SkSLType::Half)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformPreAlpha,
        ShaderSnippetDesc::new(
            "PreAlpha",
            Some("sk_csxform_prealpha"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("mode", SkSLType::Half)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformUnpremul,
        ShaderSnippetDesc::new(
            "Unpremul",
            Some("unpremul"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformForceOpaque,
        ShaderSnippetDesc::new(
            "ForceOpaque",
            Some("sk_rgb_opaque"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformSRGB,
        ShaderSnippetDesc::new(
            "sRGB",
            Some("sk_csxform_srgb"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("gabc", SkSLType::Float4), u("def", SkSLType::Float3)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformPQ,
        ShaderSnippetDesc::new(
            "PQ",
            Some("sk_csxform_pq"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("abc", SkSLType::Float3), u("def", SkSLType::Float3)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformHLG,
        ShaderSnippetDesc::new(
            "HLG",
            Some("sk_csxform_hlg"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![
                u("ootf", SkSLType::Float4),
                u("abc", SkSLType::Float3),
                u("def", SkSLType::Float3),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformHLGInv,
        ShaderSnippetDesc::new(
            "HLG^-1",
            Some("sk_csxform_hlginv"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![
                u("ootf", SkSLType::Float4),
                u("abc", SkSLType::Float3),
                u("def", SkSLType::Float3),
            ],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformGamut,
        ShaderSnippetDesc::new(
            "Gamut",
            Some("sk_csxform_gamut"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("gamut", SkSLType::Half3x3)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformPostAlpha,
        ShaderSnippetDesc::new(
            "PostAlpha",
            Some("sk_csxform_postalpha"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![u("mode", SkSLType::Half)],
        ),
    );
    set(
        BuiltInCodeSnippetID::CSXformPremul,
        ShaderSnippetDesc::new(
            "Premul",
            Some("premul"),
            snippet_flags::PRIOR_STAGE_OUTPUT,
            vec![],
        ),
    );

    // PrimitiveColor, AnalyticClip, Compose, BlendCompose, Blenders
    set(
        BuiltInCodeSnippetID::PrimitiveColor,
        ShaderSnippetDesc::new(
            "PrimitiveColor",
            Some("sk_passthrough"),
            snippet_flags::PRIMITIVE_COLOR,
            vec![],
        ),
    );
    set(
        BuiltInCodeSnippetID::AnalyticClip,
        ShaderSnippetDesc::new(
            "AnalyticClip",
            Some("sk_analytic_clip"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("xform", SkSLType::Float4),
                u("rect", SkSLType::Float4),
                u("radiiWithInverse", SkSLType::Float4),
            ],
        ),
    );
    {
        let mut s = ShaderSnippetDesc::new(
            "AnalyticAndAtlasClip",
            Some("sk_analytic_and_atlas_clip"),
            snippet_flags::LOCAL_COORDS,
            vec![
                u("xform", SkSLType::Float4),
                u("rect", SkSLType::Float4),
                u("radiiWithInverse", SkSLType::Float4),
                u("maskBounds", SkSLType::Float4),
                u("texCoordOffset", SkSLType::Float2),
                u("invAtlasSize", SkSLType::Float2),
            ],
        );
        s.textures_and_samplers = vec!["atlasSampler".to_string()];
        set(BuiltInCodeSnippetID::AnalyticAndAtlasClip, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "Compose",
            None,
            snippet_flags::PASSTHROUGH_LOCAL_COORDS,
            vec![],
        );
        s.preamble_kind = PreambleKind::Compose;
        s.num_children = 2;
        set(BuiltInCodeSnippetID::Compose, s);
    }
    {
        let mut s = ShaderSnippetDesc::new(
            "BlendCompose",
            None,
            snippet_flags::PASSTHROUGH_LOCAL_COORDS,
            vec![],
        );
        s.preamble_kind = PreambleKind::Compose;
        s.num_children = 3;
        set(BuiltInCodeSnippetID::BlendCompose, s);
    }
    set(
        BuiltInCodeSnippetID::PorterDuffBlender,
        ShaderSnippetDesc::new(
            "PorterDuffBlender",
            Some("sk_porter_duff_blend"),
            snippet_flags::PRIOR_STAGE_OUTPUT | snippet_flags::BLENDER_DST_COLOR,
            vec![u("coeffs", SkSLType::Half4)],
        ),
    );
    set(
        BuiltInCodeSnippetID::HSLCBlender,
        ShaderSnippetDesc::new(
            "HSLCBlender",
            Some("sk_hslc_blend"),
            snippet_flags::PRIOR_STAGE_OUTPUT | snippet_flags::BLENDER_DST_COLOR,
            vec![u("flipSat", SkSLType::Half2)],
        ),
    );

    // Fixed-function blend modes
    for i in 0..=BlendMode::LAST_MODE {
        let bm = BlendMode::from_i32(i).unwrap();
        let cbm = ColorBlendMode::from_i32(i).unwrap();
        let id = BuiltInCodeSnippetID::from_u32((FIXED_BLEND_ID_OFFSET + i) as u32).unwrap();
        set(
            id,
            ShaderSnippetDesc::new(
                color_bm::name(cbm),
                Some(blend_func_name(bm)),
                snippet_flags::PRIOR_STAGE_OUTPUT | snippet_flags::BLENDER_DST_COLOR,
                vec![],
            ),
        );
    }

    let mut out: Vec<ShaderSnippetDesc> = table
        .into_iter()
        .map(|entry| entry.expect("Every BuiltInCodeSnippetID must be initialized"))
        .collect();

    // Complete layout calculations for substruct snippets (matching ctor loop).
    for snippet in &mut out {
        if snippet.uniform_struct_name.is_some() {
            let mut calc = UniformOffsetCalculator::for_struct(layout);
            for u in &snippet.uniforms {
                calc.advance_offset(u.ty, u.count);
            }
            snippet.required_alignment = calc.required_alignment();
        }
    }

    out
}

// ============================================================================
// ShaderCodeDictionaryState
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RuntimeEffectKey {
    pub hash: u32,
    pub uniform_size: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MeshSpecKey {
    pub hash: u32,
    pub attribute_stride: u32,
    pub uniform_size: u32,
}

/// Pure-Rust implementation of `ShaderCodeDictionary`'s tables, key deduplication,
/// and runtime-effect / mesh-spec snippet registration.
#[derive(Clone, Debug)]
pub struct ShaderCodeDictionaryState {
    layout: Layout,
    builtins: Vec<ShaderSnippetDesc>,
    known_rte_snippets: Vec<Option<ShaderSnippetDesc>>,
    user_defined_known_snippets: Vec<ShaderSnippetDesc>,
    user_defined_snippets: Vec<ShaderSnippetDesc>,
    paint_key_to_id: HashMap<Vec<i32>, u32>,
    id_to_paint_key: Vec<Vec<i32>>,
    runtime_effect_map: HashMap<RuntimeEffectKey, i32>,
    mesh_map: HashMap<MeshSpecKey, i32>,
}

impl ShaderCodeDictionaryState {
    pub fn new(layout: Layout, legacy_linear_inset: bool) -> Self {
        Self {
            layout,
            builtins: build_builtin_snippets(layout, legacy_linear_inset),
            known_rte_snippets: vec![None; STABLE_KEY_COUNT],
            user_defined_known_snippets: Vec::new(),
            user_defined_snippets: Vec::new(),
            paint_key_to_id: HashMap::new(),
            // 0th index is reserved as Invalid
            id_to_paint_key: vec![Vec::new()],
            runtime_effect_map: HashMap::new(),
            mesh_map: HashMap::new(),
        }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Exact port of `ShaderCodeDictionary::findOrCreate(const PaintParamsKey&)`.
    /// Returns `0` (`UniquePaintParamsID::Invalid`) for an empty key.
    pub fn find_or_create_key(&mut self, key: &[i32]) -> u32 {
        if key.is_empty() {
            return 0;
        }
        if let Some(&existing) = self.paint_key_to_id.get(key) {
            return existing;
        }
        let new_id = self.id_to_paint_key.len() as u32;
        let owned = key.to_vec();
        self.paint_key_to_id.insert(owned.clone(), new_id);
        self.id_to_paint_key.push(owned);
        new_id
    }

    /// Exact port of `ShaderCodeDictionary::lookup(UniquePaintParamsID)`.
    pub fn lookup_key(&self, id: u32) -> Option<&[i32]> {
        if id == 0 {
            return None;
        }
        self.id_to_paint_key.get(id as usize).map(|v| v.as_slice())
    }

    /// Exact port of `ShaderCodeDictionary::getEntry(int)`.
    pub fn get_entry(&self, code_snippet_id: i32) -> Option<&ShaderSnippetDesc> {
        if code_snippet_id < 0 {
            return None;
        }
        if (code_snippet_id as usize) < BUILTIN_CODE_SNIPPET_ID_COUNT {
            return Some(&self.builtins[code_snippet_id as usize]);
        }
        if is_skia_known_runtime_effect(code_snippet_id) {
            let idx = (code_snippet_id - SKIA_KNOWN_RTE_START) as usize;
            return self.known_rte_snippets.get(idx).and_then(|o| o.as_ref());
        }
        if is_viable_user_defined_known_runtime_effect(code_snippet_id) {
            let idx = (code_snippet_id - USER_DEFINED_KNOWN_RTE_START) as usize;
            return self.user_defined_known_snippets.get(idx);
        }
        if is_user_defined_runtime_effect(code_snippet_id) {
            let idx = (code_snippet_id - UNKNOWN_RTE_ID_START) as usize;
            return self.user_defined_snippets.get(idx);
        }
        None
    }

    /// Exact port of `ShaderCodeDictionary::isValidID(int)`.
    pub fn is_valid_id(&self, snippet_id: i32) -> bool {
        if snippet_id < 0 {
            return false;
        }
        if (snippet_id as usize) < BUILTIN_CODE_SNIPPET_ID_COUNT {
            return true;
        }
        if is_skia_known_runtime_effect(snippet_id) {
            return true;
        }
        if self.is_user_defined_known_runtime_effect(snippet_id) {
            return true;
        }
        if is_user_defined_runtime_effect(snippet_id) {
            let idx = (snippet_id - UNKNOWN_RTE_ID_START) as usize;
            return idx < self.user_defined_snippets.len();
        }
        false
    }

    /// Exact port of `ShaderCodeDictionary::isUserDefinedKnownRuntimeEffect(int)`.
    pub fn is_user_defined_known_runtime_effect(&self, candidate: i32) -> bool {
        if !is_viable_user_defined_known_runtime_effect(candidate) {
            return false;
        }
        let idx = (candidate - USER_DEFINED_KNOWN_RTE_START) as usize;
        idx < self.user_defined_known_snippets.len()
    }

    pub fn num_user_defined_runtime_effects(&self) -> usize {
        self.user_defined_snippets.len()
    }

    pub fn num_user_defined_known_runtime_effects(&self) -> usize {
        self.user_defined_known_snippets.len()
    }

    /// Registers one user-defined known runtime effect during construction.
    /// Returns `Some(stable_id)` if newly registered, `None` if duplicate or table full.
    pub fn register_user_defined_known_runtime_effect(
        &mut self,
        hash: u32,
        uniform_size: u32,
        snippet: ShaderSnippetDesc,
    ) -> Option<i32> {
        if self.user_defined_known_snippets.len() >= USER_DEFINED_KNOWN_RTE_RESERVED_CNT as usize {
            return None;
        }
        let key = RuntimeEffectKey { hash, uniform_size };
        if self.runtime_effect_map.contains_key(&key) {
            return None;
        }
        self.user_defined_known_snippets.push(snippet);
        let stable_id =
            USER_DEFINED_KNOWN_RTE_START + (self.user_defined_known_snippets.len() as i32) - 1;
        self.runtime_effect_map.insert(key, stable_id);
        Some(stable_id)
    }

    /// Exact port of `ShaderCodeDictionary::findOrCreateRuntimeEffectSnippet`.
    /// Returns `-1` on failure.
    pub fn find_or_create_runtime_effect_snippet<F>(
        &mut self,
        stable_key: i32,
        hash: u32,
        uniform_size: u32,
        make_snippet: F,
    ) -> i32
    where
        F: FnOnce(&str) -> ShaderSnippetDesc,
    {
        if stable_key != 0 {
            if is_skia_known_runtime_effect(stable_key) {
                let idx = (stable_key - SKIA_KNOWN_RTE_START) as usize;
                if self.known_rte_snippets[idx].is_none() {
                    let name = known_rte_name(stable_key).unwrap_or("$Unknown");
                    self.known_rte_snippets[idx] = Some(make_snippet(name));
                }
                return stable_key;
            } else if is_viable_user_defined_known_runtime_effect(stable_key) {
                let idx = (stable_key - USER_DEFINED_KNOWN_RTE_START) as usize;
                if idx >= self.user_defined_known_snippets.len() {
                    return -1;
                }
                return stable_key;
            }
            return -1;
        }

        let key = RuntimeEffectKey { hash, uniform_size };
        if let Some(&existing_id) = self.runtime_effect_map.get(&key) {
            return existing_id;
        }

        let snippet = make_snippet("RuntimeEffect");
        self.user_defined_snippets.push(snippet);
        let new_id = UNKNOWN_RTE_ID_START + (self.user_defined_snippets.len() as i32) - 1;
        self.runtime_effect_map.insert(key, new_id);
        new_id
    }

    /// Exact port of `ShaderCodeDictionary::findOrCreateMeshSnippet`.
    pub fn find_or_create_mesh_snippet(
        &mut self,
        hash: u32,
        attribute_stride: u32,
        uniform_size: u32,
        num_children: i32,
    ) -> i32 {
        let key = MeshSpecKey {
            hash,
            attribute_stride,
            uniform_size,
        };
        if let Some(&existing_id) = self.mesh_map.get(&key) {
            return existing_id;
        }
        let mut snippet = ShaderSnippetDesc::new("MeshShader", None, snippet_flags::NONE, vec![]);
        snippet.preamble_kind = PreambleKind::Noop;
        snippet.num_children = num_children;
        self.user_defined_snippets.push(snippet);
        let new_id = UNKNOWN_RTE_ID_START + (self.user_defined_snippets.len() as i32) - 1;
        self.mesh_map.insert(key, new_id);
        new_id
    }
}

// ============================================================================
// ShaderNode SkSL Code Generation Helpers (`ShaderCodeDictionary.cpp`)
// ============================================================================

/// Lightweight view of a node in a decompressed `PaintParamsKey` tree for SkSL codegen.
#[derive(Clone, Debug)]
pub struct CodegenNode {
    pub code_id: i32,
    pub key_index: i32,
    pub required_flags: u32,
    pub snippet: ShaderSnippetDesc,
    pub data: Vec<u32>,
    pub children: Vec<CodegenNode>,
}

impl CodegenNode {
    pub fn expression_varying_name(&self) -> String {
        format!("{}_Var", get_mangled_name(&self.snippet.name, self.key_index))
    }
}

pub const STORAGE_BUFFER_NAME: &str = "fsStorageBuffer";

pub fn get_storage_buffer_access(ssbo_index: &str, uniform_name: &str) -> String {
    format!("combinedUniformData[{}].{}", ssbo_index, uniform_name)
}

pub fn get_mangled_name(base_name: &str, mangling_suffix: i32) -> String {
    format!("{}_{}", base_name, mangling_suffix)
}

pub fn get_mangled_uniform_name(
    uniform_ssbo_index: Option<&str>,
    uniform: &UniformSpec,
    mangling_suffix: i32,
) -> String {
    let base = if uniform.is_paint_color {
        uniform.name.clone()
    } else {
        format!("{}_{}", uniform.name, mangling_suffix)
    };
    match uniform_ssbo_index {
        Some(idx) => get_storage_buffer_access(idx, &base),
        None => base,
    }
}

pub fn get_mangled_sampler_name(tex_name: &str, mangling_suffix: i32) -> String {
    format!("{}_{}", tex_name, mangling_suffix)
}

pub fn get_mangled_struct_reference(uniform_ssbo_index: Option<&str>, key_index: i32) -> String {
    let field = format!("node_{}", key_index);
    match uniform_ssbo_index {
        Some(idx) => get_storage_buffer_access(idx, &field),
        None => field,
    }
}

pub fn stitch_csv(args: &[String]) -> String {
    args.join(", ")
}

pub fn append_defaults(list: &mut Vec<String>, required_flags: u32, args: Option<&SnippetArgs>) {
    if (required_flags & snippet_flags::PRIOR_STAGE_OUTPUT) != 0 {
        list.push(match args {
            Some(a) => a.prior_stage_output.clone(),
            None => "half4 inColor".to_string(),
        });
    }
    if (required_flags & snippet_flags::BLENDER_DST_COLOR) != 0 {
        list.push(match args {
            Some(a) => a.blender_dst_color.clone(),
            None => "half4 destColor".to_string(),
        });
    }
    if (required_flags & snippet_flags::LOCAL_COORDS) != 0 {
        list.push(match args {
            Some(a) => a.frag_coord.clone(),
            None => "float2 pos".to_string(),
        });
    }
    if (required_flags & snippet_flags::PRIMITIVE_COLOR) != 0 {
        list.push(match args {
            Some(_) => "primitiveColor".to_string(),
            None => "half4 primitiveColor".to_string(),
        });
    }
}

pub fn append_uniforms(
    list: &mut Vec<String>,
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    child_outputs: &[String],
) {
    if node.snippet.uniform_struct_name.is_some() {
        list.push(get_mangled_struct_reference(
            uniform_ssbo_index,
            node.key_index,
        ));
    } else {
        for uniform in &node.snippet.uniforms {
            list.push(get_mangled_uniform_name(
                uniform_ssbo_index,
                uniform,
                node.key_index,
            ));
        }
    }

    for tex in &node.snippet.textures_and_samplers {
        list.push(get_mangled_sampler_name(tex, node.key_index));
    }

    if (node.required_flags & snippet_flags::STORAGE_BUFFER) != 0 {
        list.push(STORAGE_BUFFER_NAME.to_string());
    }

    list.extend(child_outputs.iter().cloned());
}

pub fn emit_helper_declaration(node: &CodegenNode) -> String {
    let helper_fn_name = get_mangled_name(&node.snippet.name, node.key_index);
    let mut params = Vec::with_capacity(4);
    append_defaults(&mut params, node.required_flags, None);
    format!("half4 {}({})", helper_fn_name, stitch_csv(&params))
}

pub fn invoke_node(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    args: &SnippetArgs,
) -> String {
    let mut params = Vec::with_capacity(4);
    let fn_name = if node.children.is_empty() {
        if let Some(static_fn) = &node.snippet.static_function_name {
            append_defaults(&mut params, node.required_flags, Some(args));
            append_uniforms(&mut params, uniform_ssbo_index, node, &[]);
            static_fn.clone()
        } else {
            append_defaults(&mut params, node.required_flags, Some(args));
            get_mangled_name(&node.snippet.name, node.key_index)
        }
    } else {
        append_defaults(&mut params, node.required_flags, Some(args));
        get_mangled_name(&node.snippet.name, node.key_index)
    };
    format!("{}({})", fn_name, stitch_csv(&params))
}

pub fn invoke_and_assign(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    args: &SnippetArgs,
    debug_comments: bool,
    func_body: &mut String,
) -> String {
    let expr = invoke_node(uniform_ssbo_index, node, args);
    let output_var = get_mangled_name("outColor", node.key_index);
    if debug_comments {
        func_body.push_str(&format!(
            "// [{}] {}\nhalf4 {} = {};",
            node.key_index, node.snippet.name, output_var, expr
        ));
    } else {
        func_body.push_str(&format!("half4 {} = {};", output_var, expr));
    }
    output_var
}

pub fn generate_default_preamble(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    debug_comments: bool,
) -> String {
    if node.children.is_empty() {
        return String::new();
    }
    let mut code = format!("{} {{", emit_helper_declaration(node));
    let default_args = SnippetArgs::default();
    let mut child_outputs = Vec::with_capacity(node.children.len());
    for child in &node.children {
        child_outputs.push(invoke_and_assign(
            uniform_ssbo_index,
            child,
            &default_args,
            debug_comments,
            &mut code,
        ));
    }
    let mut params = Vec::new();
    append_defaults(&mut params, node.required_flags, Some(&default_args));
    append_uniforms(&mut params, uniform_ssbo_index, node, &child_outputs);
    let static_fn = node
        .snippet
        .static_function_name
        .as_deref()
        .unwrap_or("");
    code.push_str(&format!("return {}({});}}", static_fn, stitch_csv(&params)));
    code
}

pub fn generate_solid_color_expression(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
) -> String {
    let uniform = get_mangled_uniform_name(
        uniform_ssbo_index,
        &node.snippet.uniforms[0],
        node.key_index,
    );
    format!("half4({})", uniform)
}

pub fn generate_solid_color_preamble(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
) -> String {
    let mut code = format!("{} {{return ", emit_helper_declaration(node));
    if (node.required_flags & snippet_flags::LIFT_EXPRESSION) != 0 {
        code.push_str(&node.expression_varying_name());
    } else if (node.required_flags & snippet_flags::OMIT_EXPRESSION) != 0 {
        code.push_str("half4(0)");
    } else {
        code.push_str(&generate_solid_color_expression(uniform_ssbo_index, node));
    }
    code.push_str(";}");
    code
}

pub fn generate_local_matrix_expression(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    args: &SnippetArgs,
) -> String {
    let upper2x2 = get_mangled_uniform_name(
        uniform_ssbo_index,
        &node.snippet.uniforms[0],
        node.key_index,
    );
    let translation = get_mangled_uniform_name(
        uniform_ssbo_index,
        &node.snippet.uniforms[1],
        node.key_index,
    );
    format!(
        "float2x2({}.xy, {}.zw)*{} + {}",
        upper2x2, upper2x2, args.frag_coord, translation
    )
}

pub fn generate_coord_normalize_expression(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    args: &SnippetArgs,
) -> String {
    let uniform = get_mangled_uniform_name(
        uniform_ssbo_index,
        &node.snippet.uniforms[0],
        node.key_index,
    );
    format!("({} * {})", uniform, args.frag_coord)
}

pub fn generate_coord_manipulation_preamble(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
) -> String {
    let default_args = SnippetArgs::default();
    let mut local_args = default_args.clone();
    let mut perspective_statement = String::new();

    if !node.children.is_empty()
        && (node.children[0].required_flags & snippet_flags::LOCAL_COORDS) != 0
    {
        let control_uni = get_mangled_uniform_name(
            uniform_ssbo_index,
            &node.snippet.uniforms[0],
            node.key_index,
        );
        if node.code_id == BuiltInCodeSnippetID::LocalMatrixShader as i32 {
            if (node.required_flags & snippet_flags::LIFT_EXPRESSION) != 0 {
                local_args.frag_coord = node.expression_varying_name();
            } else if (node.required_flags & snippet_flags::OMIT_EXPRESSION) == 0 {
                local_args.frag_coord =
                    generate_local_matrix_expression(uniform_ssbo_index, node, &default_args);
            }
        } else if node.code_id == BuiltInCodeSnippetID::LocalMatrixShaderPersp as i32 {
            perspective_statement = format!(
                "float3 perspCoord = {} * {}.xy1;",
                control_uni, default_args.frag_coord
            );
            local_args.frag_coord = "perspCoord.xy / perspCoord.z".to_string();
        } else if node.code_id == BuiltInCodeSnippetID::CoordNormalizeShader as i32 {
            if (node.required_flags & snippet_flags::LIFT_EXPRESSION) != 0 {
                local_args.frag_coord = node.expression_varying_name();
            } else if (node.required_flags & snippet_flags::OMIT_EXPRESSION) == 0 {
                local_args.frag_coord =
                    generate_coord_normalize_expression(uniform_ssbo_index, node, &default_args);
            }
        } else {
            // kCoordClampShader
            local_args.frag_coord = format!(
                "clamp({}, {}.LT, {}.RB)",
                default_args.frag_coord, control_uni, control_uni
            );
        }
    }

    let decl = emit_helper_declaration(node);
    let invoke_child = invoke_node(uniform_ssbo_index, &node.children[0], &local_args);
    format!("{} {{ {} return {}; }}", decl, perspective_statement, invoke_child)
}

pub fn generate_compose_preamble(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
) -> String {
    let outer = node.children.last().expect("Compose must have >= 2 children");
    let default_args = SnippetArgs::default();
    let mut outer_args = default_args.clone();
    let mut child = 0usize;
    if (outer.required_flags & snippet_flags::LOCAL_COORDS) != 0 {
        outer_args.frag_coord = invoke_node(uniform_ssbo_index, &node.children[child], &default_args);
        child += 1;
    }
    if (outer.required_flags & snippet_flags::PRIOR_STAGE_OUTPUT) != 0 {
        outer_args.prior_stage_output =
            invoke_node(uniform_ssbo_index, &node.children[child], &default_args);
        child += 1;
    }
    if (outer.required_flags & snippet_flags::BLENDER_DST_COLOR) != 0 {
        outer_args.blender_dst_color =
            invoke_node(uniform_ssbo_index, &node.children[child], &default_args);
    }
    let decl = emit_helper_declaration(node);
    let invoke_outer = invoke_node(uniform_ssbo_index, outer, &outer_args);
    format!("{} {{ return {}; }}", decl, invoke_outer)
}

pub fn generate_liftable_expression(
    uniform_ssbo_index: Option<&str>,
    node: &CodegenNode,
    args: &SnippetArgs,
) -> Option<String> {
    match node.snippet.liftable_expr_kind {
        LiftableExprKind::None => None,
        LiftableExprKind::SolidColor => {
            Some(generate_solid_color_expression(uniform_ssbo_index, node))
        }
        LiftableExprKind::LocalMatrix => Some(generate_local_matrix_expression(
            uniform_ssbo_index,
            node,
            args,
        )),
        LiftableExprKind::CoordNormalize => Some(generate_coord_normalize_expression(
            uniform_ssbo_index,
            node,
            args,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_builtin_snippets_unique_and_valid() {
        let snippets = build_builtin_snippets(Layout::Std140, false);
        assert_eq!(snippets.len(), BUILTIN_CODE_SNIPPET_ID_COUNT);
        let mut names = HashSet::new();
        for s in &snippets {
            assert!(!s.name.is_empty());
            assert!(
                s.static_function_name.is_some() || s.preamble_kind != PreambleKind::Default,
                "snippet {} missing static_fn and preamble",
                s.name
            );
            assert!(names.insert(s.name.clone()), "duplicate snippet name {}", s.name);
        }
        assert_eq!(
            snippets[BuiltInCodeSnippetID::FixedBlendSrcOver as usize].name,
            "SrcOver"
        );
        assert_eq!(
            snippets[BuiltInCodeSnippetID::FixedBlendSrcOver as usize]
                .static_function_name
                .as_deref(),
            Some("blend_src_over")
        );
    }

    #[test]
    fn dictionary_key_and_rte_dedup() {
        let mut dict = ShaderCodeDictionaryState::new(Layout::Std140, false);
        assert_eq!(dict.find_or_create_key(&[]), 0);
        assert!(dict.lookup_key(0).is_none());

        let k1 = vec![-1, BuiltInCodeSnippetID::SolidColorShader as i32, -2, BuiltInCodeSnippetID::FixedBlendSrcOver as i32];
        let id1 = dict.find_or_create_key(&k1);
        assert_eq!(id1, 1);
        assert_eq!(dict.find_or_create_key(&k1), 1);
        assert_eq!(dict.lookup_key(1), Some(k1.as_slice()));

        let known_id = dict.find_or_create_runtime_effect_snippet(501, 0, 0, |name| {
            let mut s = ShaderSnippetDesc::new(name, None, snippet_flags::LOCAL_COORDS, vec![]);
            s.preamble_kind = PreambleKind::RuntimeShader;
            s
        });
        assert_eq!(known_id, 501);
        assert_eq!(dict.get_entry(501).unwrap().name, "$1DBlur4");

        let ud_known = dict
            .register_user_defined_known_runtime_effect(
                0x1111,
                16,
                ShaderSnippetDesc::new("MyKnown", None, snippet_flags::LOCAL_COORDS, vec![]),
            )
            .unwrap();
        assert_eq!(ud_known, USER_DEFINED_KNOWN_RTE_START);
        assert!(dict.is_user_defined_known_runtime_effect(ud_known));
        assert!(!dict.is_user_defined_known_runtime_effect(ud_known + 1));

        // Duplicate hash+uniform_size reuses user-defined known ID
        let found = dict.find_or_create_runtime_effect_snippet(0, 0x1111, 16, |_| {
            panic!("should deduplicate")
        });
        assert_eq!(found, ud_known);

        // Unknown runtime effect gets ID >= 1100
        let unk = dict.find_or_create_runtime_effect_snippet(0, 0x2222, 8, |name| {
            let mut s = ShaderSnippetDesc::new(name, None, snippet_flags::PRIOR_STAGE_OUTPUT, vec![]);
            s.preamble_kind = PreambleKind::RuntimeShader;
            s
        });
        assert_eq!(unk, UNKNOWN_RTE_ID_START);
        assert_eq!(dict.num_user_defined_runtime_effects(), 1);
        assert_eq!(dict.num_user_defined_known_runtime_effects(), 1);
    }

    #[test]
    fn codegen_solid_color_and_local_matrix() {
        let dict = ShaderCodeDictionaryState::new(Layout::Std140, false);
        let solid = CodegenNode {
            code_id: BuiltInCodeSnippetID::SolidColorShader as i32,
            key_index: 1,
            required_flags: snippet_flags::NONE,
            snippet: dict
                .get_entry(BuiltInCodeSnippetID::SolidColorShader as i32)
                .unwrap()
                .clone(),
            data: vec![],
            children: vec![],
        };
        assert_eq!(
            generate_solid_color_preamble(None, &solid),
            "half4 SolidColor_1() {return half4(color_1);}"
        );
        assert_eq!(
            generate_solid_color_preamble(Some("uniformSsboIndex"), &solid),
            "half4 SolidColor_1() {return half4(combinedUniformData[uniformSsboIndex].color_1);}"
        );
    }
}
