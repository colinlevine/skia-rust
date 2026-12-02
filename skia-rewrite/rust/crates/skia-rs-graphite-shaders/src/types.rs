//! Core types, enums, constants, and uniform offset layout calculator shared across
//! `skia-rs-graphite-shaders`.
//!
//! Every discriminant and bit-layout constant matches the upstream Graphite C++ headers
//! (`BuiltInCodeSnippetID.h`, `ShaderCodeDictionary.h`, `PaintParamsKey.h`, `ResourceTypes.h`,
//! `DrawTypes.h`, `DescriptorData.h`, `Caps.h`, `KeyContext.h`, `SkKnownRuntimeEffects.h`).

use skia_rs_gpu_shared::blend::BlendMode;
use skia_rs_sksl_core::type_shared::SkSLType;

// ============================================================================
// BuiltInCodeSnippetID (`src/gpu/graphite/BuiltInCodeSnippetID.h`)
// ============================================================================

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BuiltInCodeSnippetID {
    Error = 0,
    PriorOutput = 1,

    // SkShader code snippets
    SolidColorShader = 2,
    RGBPaintColor = 3,
    AlphaOnlyPaintColor = 4,
    LinearGradientShader4 = 5,
    LinearGradientShader8 = 6,
    LinearGradientShaderTexture = 7,
    LinearGradientShaderBuffer = 8,
    RadialGradientShader4 = 9,
    RadialGradientShader8 = 10,
    RadialGradientShaderTexture = 11,
    RadialGradientShaderBuffer = 12,
    SweepGradientShader4 = 13,
    SweepGradientShader8 = 14,
    SweepGradientShaderTexture = 15,
    SweepGradientShaderBuffer = 16,
    ConicalGradientShader4 = 17,
    ConicalGradientShader8 = 18,
    ConicalGradientShaderTexture = 19,
    ConicalGradientShaderBuffer = 20,

    LocalMatrixShader = 21,
    LocalMatrixShaderPersp = 22,
    ImageShader = 23,
    ImageShaderClamp = 24,
    CubicImageShader = 25,
    HWImageShader = 26,
    YUVImageShader = 27,
    PackedYUVImageShader = 28,
    CubicYUVImageShader = 29,
    HWYUVImageShader = 30,
    HWYUVNoSwizzleImageShader = 31,
    CoordNormalizeShader = 32,
    CoordClampShader = 33,
    DitherShader = 34,
    PerlinNoiseShader = 35,

    // SkColorFilter code snippets
    MatrixColorFilter = 36,
    HSLMatrixColorFilter = 37,
    TableColorFilter = 38,
    GaussianColorFilter = 39,

    // Color space transform stages
    CSXformAlphaOnly = 40,
    CSXformPreAlpha = 41,
    CSXformUnpremul = 42,
    CSXformForceOpaque = 43,
    CSXformSRGB = 44,
    CSXformPQ = 45,
    CSXformHLG = 46,
    CSXformHLGInv = 47,
    CSXformGamut = 48,
    CSXformPostAlpha = 49,
    CSXformPremul = 50,

    PrimitiveColor = 51,
    AnalyticClip = 52,
    AnalyticAndAtlasClip = 53,
    Compose = 54,
    BlendCompose = 55,

    // SkBlender code snippets
    PorterDuffBlender = 56,
    HSLCBlender = 57,

    // Fixed blend modes (must be contiguous and match SkBlendMode)
    FixedBlendClear = 58,
    FixedBlendSrc = 59,
    FixedBlendDst = 60,
    FixedBlendSrcOver = 61,
    FixedBlendDstOver = 62,
    FixedBlendSrcIn = 63,
    FixedBlendDstIn = 64,
    FixedBlendSrcOut = 65,
    FixedBlendDstOut = 66,
    FixedBlendSrcATop = 67,
    FixedBlendDstATop = 68,
    FixedBlendXor = 69,
    FixedBlendPlus = 70,
    FixedBlendModulate = 71,
    FixedBlendScreen = 72,
    FixedBlendOverlay = 73,
    FixedBlendDarken = 74,
    FixedBlendLighten = 75,
    FixedBlendColorDodge = 76,
    FixedBlendColorBurn = 77,
    FixedBlendHardLight = 78,
    FixedBlendSoftLight = 79,
    FixedBlendDifference = 80,
    FixedBlendExclusion = 81,
    FixedBlendMultiply = 82,
    FixedBlendHue = 83,
    FixedBlendSaturation = 84,
    FixedBlendColor = 85,
    FixedBlendLuminosity = 86,
}

pub const FIRST_FIXED_BLEND: u32 = BuiltInCodeSnippetID::FixedBlendClear as u32;
pub const LAST_BUILTIN_SNIPPET: u32 = BuiltInCodeSnippetID::FixedBlendLuminosity as u32;
pub const BUILTIN_CODE_SNIPPET_ID_COUNT: usize = (LAST_BUILTIN_SNIPPET as usize) + 1;
pub const FIXED_BLEND_ID_OFFSET: i32 = FIRST_FIXED_BLEND as i32;

impl BuiltInCodeSnippetID {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Error),
            1 => Some(Self::PriorOutput),
            2 => Some(Self::SolidColorShader),
            3 => Some(Self::RGBPaintColor),
            4 => Some(Self::AlphaOnlyPaintColor),
            5 => Some(Self::LinearGradientShader4),
            6 => Some(Self::LinearGradientShader8),
            7 => Some(Self::LinearGradientShaderTexture),
            8 => Some(Self::LinearGradientShaderBuffer),
            9 => Some(Self::RadialGradientShader4),
            10 => Some(Self::RadialGradientShader8),
            11 => Some(Self::RadialGradientShaderTexture),
            12 => Some(Self::RadialGradientShaderBuffer),
            13 => Some(Self::SweepGradientShader4),
            14 => Some(Self::SweepGradientShader8),
            15 => Some(Self::SweepGradientShaderTexture),
            16 => Some(Self::SweepGradientShaderBuffer),
            17 => Some(Self::ConicalGradientShader4),
            18 => Some(Self::ConicalGradientShader8),
            19 => Some(Self::ConicalGradientShaderTexture),
            20 => Some(Self::ConicalGradientShaderBuffer),
            21 => Some(Self::LocalMatrixShader),
            22 => Some(Self::LocalMatrixShaderPersp),
            23 => Some(Self::ImageShader),
            24 => Some(Self::ImageShaderClamp),
            25 => Some(Self::CubicImageShader),
            26 => Some(Self::HWImageShader),
            27 => Some(Self::YUVImageShader),
            28 => Some(Self::PackedYUVImageShader),
            29 => Some(Self::CubicYUVImageShader),
            30 => Some(Self::HWYUVImageShader),
            31 => Some(Self::HWYUVNoSwizzleImageShader),
            32 => Some(Self::CoordNormalizeShader),
            33 => Some(Self::CoordClampShader),
            34 => Some(Self::DitherShader),
            35 => Some(Self::PerlinNoiseShader),
            36 => Some(Self::MatrixColorFilter),
            37 => Some(Self::HSLMatrixColorFilter),
            38 => Some(Self::TableColorFilter),
            39 => Some(Self::GaussianColorFilter),
            40 => Some(Self::CSXformAlphaOnly),
            41 => Some(Self::CSXformPreAlpha),
            42 => Some(Self::CSXformUnpremul),
            43 => Some(Self::CSXformForceOpaque),
            44 => Some(Self::CSXformSRGB),
            45 => Some(Self::CSXformPQ),
            46 => Some(Self::CSXformHLG),
            47 => Some(Self::CSXformHLGInv),
            48 => Some(Self::CSXformGamut),
            49 => Some(Self::CSXformPostAlpha),
            50 => Some(Self::CSXformPremul),
            51 => Some(Self::PrimitiveColor),
            52 => Some(Self::AnalyticClip),
            53 => Some(Self::AnalyticAndAtlasClip),
            54 => Some(Self::Compose),
            55 => Some(Self::BlendCompose),
            56 => Some(Self::PorterDuffBlender),
            57 => Some(Self::HSLCBlender),
            58 => Some(Self::FixedBlendClear),
            59 => Some(Self::FixedBlendSrc),
            60 => Some(Self::FixedBlendDst),
            61 => Some(Self::FixedBlendSrcOver),
            62 => Some(Self::FixedBlendDstOver),
            63 => Some(Self::FixedBlendSrcIn),
            64 => Some(Self::FixedBlendDstIn),
            65 => Some(Self::FixedBlendSrcOut),
            66 => Some(Self::FixedBlendDstOut),
            67 => Some(Self::FixedBlendSrcATop),
            68 => Some(Self::FixedBlendDstATop),
            69 => Some(Self::FixedBlendXor),
            70 => Some(Self::FixedBlendPlus),
            71 => Some(Self::FixedBlendModulate),
            72 => Some(Self::FixedBlendScreen),
            73 => Some(Self::FixedBlendOverlay),
            74 => Some(Self::FixedBlendDarken),
            75 => Some(Self::FixedBlendLighten),
            76 => Some(Self::FixedBlendColorDodge),
            77 => Some(Self::FixedBlendColorBurn),
            78 => Some(Self::FixedBlendHardLight),
            79 => Some(Self::FixedBlendSoftLight),
            80 => Some(Self::FixedBlendDifference),
            81 => Some(Self::FixedBlendExclusion),
            82 => Some(Self::FixedBlendMultiply),
            83 => Some(Self::FixedBlendHue),
            84 => Some(Self::FixedBlendSaturation),
            85 => Some(Self::FixedBlendColor),
            86 => Some(Self::FixedBlendLuminosity),
            _ => None,
        }
    }

    pub const fn from_fixed_blend(mode: BlendMode) -> Self {
        let id = FIRST_FIXED_BLEND + (mode as u32);
        match Self::from_u32(id) {
            Some(s) => s,
            None => Self::FixedBlendSrcOver,
        }
    }

    pub const fn to_fixed_blend(self) -> Option<BlendMode> {
        let v = self as u32;
        if v >= FIRST_FIXED_BLEND && v <= LAST_BUILTIN_SNIPPET {
            BlendMode::from_i32((v - FIRST_FIXED_BLEND) as i32)
        } else {
            None
        }
    }
}

// ============================================================================
// KnownRuntimeEffects (`src/core/SkKnownRuntimeEffects.h`)
// ============================================================================

pub const SKIA_BUILTIN_RESERVED_CNT: i32 = 500;
pub const SKIA_KNOWN_RTE_RESERVED_CNT: i32 = 500;
pub const USER_DEFINED_KNOWN_RTE_RESERVED_CNT: i32 = 100;

pub const SKIA_KNOWN_RTE_START: i32 = SKIA_BUILTIN_RESERVED_CNT;
pub const SKIA_KNOWN_RTE_END: i32 = SKIA_KNOWN_RTE_START + SKIA_KNOWN_RTE_RESERVED_CNT;

pub const USER_DEFINED_KNOWN_RTE_START: i32 = SKIA_KNOWN_RTE_END;
pub const USER_DEFINED_KNOWN_RTE_END: i32 =
    USER_DEFINED_KNOWN_RTE_START + USER_DEFINED_KNOWN_RTE_RESERVED_CNT;

pub const UNKNOWN_RTE_ID_START: i32 = USER_DEFINED_KNOWN_RTE_END;

/// Number of `SkKnownRuntimeEffects::StableKey` entries (`kInvalid..=kOverdraw`).
pub const STABLE_KEY_COUNT: usize = 29;

/// Exact port of `SkKnownRuntimeEffects::IsSkiaKnownRuntimeEffect`.
pub const fn is_skia_known_runtime_effect(candidate: i32) -> bool {
    candidate >= SKIA_KNOWN_RTE_START
        && candidate < SKIA_KNOWN_RTE_START + (STABLE_KEY_COUNT as i32)
}

/// Exact port of `SkKnownRuntimeEffects::IsViableUserDefinedKnownRuntimeEffect`.
pub const fn is_viable_user_defined_known_runtime_effect(candidate: i32) -> bool {
    candidate >= USER_DEFINED_KNOWN_RTE_START && candidate < USER_DEFINED_KNOWN_RTE_END
}

/// Exact port of `SkKnownRuntimeEffects::IsUserDefinedRuntimeEffect`.
pub const fn is_user_defined_runtime_effect(candidate: i32) -> bool {
    candidate >= UNKNOWN_RTE_ID_START
}

/// Exact port of `get_known_rte_name(StableKey)` in `ShaderCodeDictionary.cpp`.
pub const fn known_rte_name(stable_key: i32) -> Option<&'static str> {
    match stable_key - SKIA_KNOWN_RTE_START {
        0 => Some("$Invalid"),
        1 => Some("$1DBlur4"),
        2 => Some("$1DBlur8"),
        3 => Some("$1DBlur12"),
        4 => Some("$1DBlur16"),
        5 => Some("$1DBlur20"),
        6 => Some("$1DBlur28"),
        7 => Some("$2DBlur4"),
        8 => Some("$2DBlur8"),
        9 => Some("$2DBlur12"),
        10 => Some("$2DBlur16"),
        11 => Some("$2DBlur20"),
        12 => Some("$2DBlur28"),
        13 => Some("$Blend"),
        14 => Some("$Decal"),
        15 => Some("$Displacement"),
        16 => Some("$Lighting"),
        17 => Some("$LinearMorphology"),
        18 => Some("$Magnifier"),
        19 => Some("$MatrixConvUniforms"),
        20 => Some("$MatrixConvTexSm"),
        21 => Some("$MatrixConvTexLg"),
        22 => Some("$Normal"),
        23 => Some("$SparseMorphology"),
        24 => Some("$Arithmetic"),
        25 => Some("$HighContrast"),
        26 => Some("$Lerp"),
        27 => Some("$Luma"),
        28 => Some("$Overdraw"),
        _ => None,
    }
}

// ============================================================================
// SnippetRequirementFlags & LiftableExpressionType (`ShaderCodeDictionary.h`)
// ============================================================================

pub mod snippet_flags {
    pub const NONE: u32 = 0x0;
    pub const LOCAL_COORDS: u32 = 0x1;
    pub const PRIOR_STAGE_OUTPUT: u32 = 0x2;
    pub const BLENDER_DST_COLOR: u32 = 0x4;
    pub const PRIMITIVE_COLOR: u32 = 0x8;
    pub const STORAGE_BUFFER: u32 = 0x10;
    pub const STORES_SAMPLER_DESC_DATA: u32 = 0x20;
    pub const PASSTHROUGH_LOCAL_COORDS: u32 = 0x40;
    pub const LIFT_EXPRESSION: u32 = 0x80;
    pub const OMIT_EXPRESSION: u32 = 0x100;
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LiftableExpressionType {
    None = 0,
    LocalCoords = 1,
    PriorStageOutput = 2,
}

impl LiftableExpressionType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::LocalCoords),
            2 => Some(Self::PriorStageOutput),
            _ => None,
        }
    }

    pub const fn sksl_type(self) -> SkSLType {
        match self {
            Self::None => SkSLType::Void,
            Self::LocalCoords => SkSLType::Float2,
            Self::PriorStageOutput => SkSLType::Half4,
        }
    }
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Interpolation {
    Perspective = 0,
    Linear = 1,
    Flat = 2,
}

impl Interpolation {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Perspective),
            1 => Some(Self::Linear),
            2 => Some(Self::Flat),
            _ => None,
        }
    }

    pub const fn qualifier_prefix(self) -> &'static str {
        match self {
            Self::Perspective => "",
            Self::Linear => "noperspective ",
            Self::Flat => "flat ",
        }
    }
}

// ============================================================================
// RootBlockType (`PaintParamsKey.h`)
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RootBlockType {
    SrcColor = -1,
    FinalBlend = -2,
    Clip = -3,
    MeshShader = -4,
}

impl RootBlockType {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            -1 => Some(Self::SrcColor),
            -2 => Some(Self::FinalBlend),
            -3 => Some(Self::Clip),
            -4 => Some(Self::MeshShader),
            _ => None,
        }
    }

    pub const fn multiline_prefix(self) -> &'static str {
        match self {
            Self::SrcColor => "[RootSrcColor] ",
            Self::FinalBlend => "[RootFinalBlend] ",
            Self::Clip => "[RootClip] ",
            Self::MeshShader => "[RootMeshShader] ",
        }
    }
}

// ============================================================================
// DstReadStrategy, Coverage, DstUsage, KeyGenFlags, PipelineFlags, CompareOp
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DstReadStrategy {
    NoneRequired = 0,
    TextureCopy = 1,
    TextureSample = 2,
    ReadFromInput = 3,
    FramebufferFetch = 4,
}

impl DstReadStrategy {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::NoneRequired),
            1 => Some(Self::TextureCopy),
            2 => Some(Self::TextureSample),
            3 => Some(Self::ReadFromInput),
            4 => Some(Self::FramebufferFetch),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoneRequired => "NoneRequired",
            Self::TextureCopy => "TextureCopy",
            Self::TextureSample => "TextureSample",
            Self::ReadFromInput => "ReadFromInput",
            Self::FramebufferFetch => "FramebufferFetch",
        }
    }
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Coverage {
    None = 0,
    SingleChannel = 1,
    LCD = 2,
}

impl Coverage {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::SingleChannel),
            2 => Some(Self::LCD),
            _ => None,
        }
    }
}

pub mod dst_usage {
    pub const NONE: u8 = 0;
    pub const DEPENDS_ON_DST: u8 = 0b0001;
    pub const DST_READ_REQUIRED: u8 = 0b0010;
    pub const ADVANCED_BLEND: u8 = 0b0100;
    pub const DST_ONLY_USED_BY_RENDERER: u8 = 0b1000;
}

pub mod key_gen_flags {
    pub const DEFAULT: u8 = 0x0;
    pub const DISABLE_SAMPLING_OPTIMIZATION: u8 = 0x1;
    pub const SPECIALIZE_COLOR_SPACE_XFORM: u8 = 0x2;
    pub const DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION: u8 = 0x4;
    pub const PREFER_FIXED_SRC_BLEND: u8 = 0x8;
}

pub mod pipeline_creation_flags {
    pub const NONE: u8 = 0b000;
    pub const FOR_PRECOMPILATION: u8 = 0b001;
}

pub mod pipeline_stage_flags {
    pub const NONE: u8 = 0;
    pub const VERTEX_SHADER: u8 = 0b001;
    pub const FRAGMENT_SHADER: u8 = 0b010;
    pub const COMPUTE: u8 = 0b100;
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CompareOp {
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BackendApi {
    Dawn = 0,
    Metal = 1,
    Vulkan = 2,
    Mock = 3,
    Unsupported = 4,
}

impl BackendApi {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Dawn),
            1 => Some(Self::Metal),
            2 => Some(Self::Vulkan),
            3 => Some(Self::Mock),
            4 => Some(Self::Unsupported),
            _ => None,
        }
    }
}

// ============================================================================
// Layout & UniformOffsetCalculator (`src/gpu/graphite/layout/UniformManager.h/.cpp`)
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    Invalid = 0,
    Std140 = 1,
    Std140F16 = 2,
    Std430 = 3,
    Std430F16 = 4,
    Metal = 5,
}

impl Layout {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Invalid),
            1 => Some(Self::Std140),
            2 => Some(Self::Std140F16),
            3 => Some(Self::Std430),
            4 => Some(Self::Std430F16),
            5 => Some(Self::Metal),
            _ => None,
        }
    }

    pub const fn pad_vec3_size(self) -> bool {
        matches!(self, Self::Metal)
    }

    pub const fn align_arrays_to_16(self) -> bool {
        matches!(self, Self::Std140 | Self::Std140F16)
    }

    pub const fn use_full_precision(self) -> bool {
        matches!(self, Self::Std140 | Self::Std430)
    }
}

#[inline]
const fn next_pow2(n: i32) -> i32 {
    if n <= 1 {
        1
    } else if n <= 2 {
        2
    } else if n <= 4 {
        4
    } else {
        (n as u32).next_power_of_two() as i32
    }
}

#[inline]
const fn align_to(offset: i32, align: i32) -> i32 {
    (offset + align - 1) & !(align - 1)
}

/// Exact port of `skgpu::graphite::UniformOffsetCalculator`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformOffsetCalculator {
    layout: Layout,
    offset: i32,
    req_alignment: i32,
}

impl UniformOffsetCalculator {
    pub const NON_ARRAY: i32 = 0;

    pub const fn for_top_level(layout: Layout, offset: i32) -> Self {
        Self {
            layout,
            offset,
            req_alignment: 1,
        }
    }

    pub const fn for_struct(layout: Layout) -> Self {
        let req_alignment = if layout.align_arrays_to_16() { 16 } else { 1 };
        Self {
            layout,
            offset: 0,
            req_alignment,
        }
    }

    pub const fn layout(&self) -> Layout {
        self.layout
    }

    pub const fn size(&self) -> i32 {
        self.offset
    }

    pub const fn required_alignment(&self) -> i32 {
        self.req_alignment
    }

    pub fn advance_offset(&mut self, ty: SkSLType, mut count: i32) -> i32 {
        let mut dimension = ty.matrix_size();
        if dimension > 0 {
            count = count.max(1) * dimension;
        } else {
            dimension = ty.vec_length();
        }
        debug_assert!((1..=4).contains(&dimension));

        let is_array = count > Self::NON_ARRAY;
        let force_align_16 = is_array && self.layout.align_arrays_to_16();
        if force_align_16 || (dimension == 3 && (is_array || self.layout.pad_vec3_size())) {
            dimension = 4;
        }

        let primitive_size = if self.layout.use_full_precision()
            || ty.is_full_precision_numeric_type()
            || force_align_16
        {
            4
        } else {
            2
        };

        let align = next_pow2(dimension) * primitive_size;
        let aligned_offset = align_to(self.offset, align);
        self.offset = aligned_offset + dimension * primitive_size * count.max(1);
        if align > self.req_alignment {
            self.req_alignment = align;
        }
        aligned_offset
    }

    pub fn advance_struct(&mut self, substruct: &UniformOffsetCalculator, count: i32) -> i32 {
        debug_assert_eq!(substruct.layout, self.layout);
        let base_alignment = substruct.required_alignment();
        let aligned_size = align_to(substruct.size(), base_alignment);
        let aligned_offset = align_to(self.offset, base_alignment);
        self.offset = aligned_offset + aligned_size * count.max(1);
        if base_alignment > self.req_alignment {
            self.req_alignment = base_alignment;
        }
        aligned_offset
    }
}

// ============================================================================
// UniformSpec, VaryingSpec, AttributeSpec, SamplerDesc, ResourceBindingRequirements
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniformSpec {
    pub name: String,
    pub ty: SkSLType,
    pub count: i32,
    pub is_paint_color: bool,
}

impl UniformSpec {
    pub fn new(name: impl Into<String>, ty: SkSLType, count: i32) -> Self {
        Self {
            name: name.into(),
            ty,
            count,
            is_paint_color: false,
        }
    }

    pub fn paint_color() -> Self {
        Self {
            name: "paintColor".to_string(),
            ty: SkSLType::k_float4(),
            count: 0,
            is_paint_color: true,
        }
    }
}

trait SkSLTypeExt {
    fn k_float4() -> SkSLType;
}

impl SkSLTypeExt for SkSLType {
    fn k_float4() -> SkSLType {
        SkSLType::Float4
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaryingSpec {
    pub name: String,
    pub gpu_type: SkSLType,
    pub interpolation: Interpolation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeSpec {
    pub name: String,
    pub gpu_type: SkSLType,
}

/// Exact bit-layout representation of `skgpu::graphite::SamplerDesc`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SamplerDesc {
    pub desc: u32,
    pub format: u32,
    pub external_format_msbs: u32,
}

impl SamplerDesc {
    pub const NUM_TILE_MODE_BITS: u32 = 2;
    pub const NUM_FILTER_MODE_BITS: u32 = 1;
    pub const NUM_MIPMAP_MODE_BITS: u32 = 2;

    pub const TILE_MODE_X_SHIFT: u32 = 0;
    pub const TILE_MODE_Y_SHIFT: u32 = Self::TILE_MODE_X_SHIFT + Self::NUM_TILE_MODE_BITS;
    pub const FILTER_MODE_SHIFT: u32 = Self::TILE_MODE_Y_SHIFT + Self::NUM_TILE_MODE_BITS;
    pub const MIPMAP_MODE_SHIFT: u32 = Self::FILTER_MODE_SHIFT + Self::NUM_FILTER_MODE_BITS;
    pub const IMMUTABLE_SAMPLER_INFO_SHIFT: u32 =
        Self::MIPMAP_MODE_SHIFT + Self::NUM_MIPMAP_MODE_BITS;

    pub const INT32S_NEEDED_KNOWN_FORMAT: usize = 2;
    pub const INT32S_NEEDED_EXTERNAL_FORMAT: usize = 3;

    pub const fn new(desc: u32, format: u32, external_format_msbs: u32) -> Self {
        Self {
            desc,
            format,
            external_format_msbs,
        }
    }

    pub const fn is_immutable(self) -> bool {
        (self.desc >> Self::IMMUTABLE_SAMPLER_INFO_SHIFT) != 0
    }

    pub const fn uses_external_format(self) -> bool {
        ((self.desc >> Self::IMMUTABLE_SAMPLER_INFO_SHIFT) & 0b1) != 0
    }

    pub const fn span_len(self) -> usize {
        1 + (self.is_immutable() as usize) + (self.uses_external_format() as usize)
    }

    pub fn words(self) -> [u32; 3] {
        [self.desc, self.format, self.external_format_msbs]
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ResourceBindingRequirements {
    pub backend_api: BackendApi,
    pub uniform_buffer_layout: Layout,
    pub storage_buffer_layout: Layout,
    pub separate_texture_and_sampler_binding: bool,
    pub use_push_constants_for_intrinsic_constants: bool,
    pub compute_uses_distinct_idx_ranges_for_textures: bool,
    pub uniforms_set_idx: i32,
    pub texture_sampler_set_idx: i32,
    pub input_attachment_set_idx: i32,
    pub intrinsic_buffer_binding: i32,
    pub combined_uniform_buffer_binding: i32,
    pub storage_buffer_binding: i32,
    pub max_fallback_texture_size: i32,
}

impl ResourceBindingRequirements {
    pub const UNASSIGNED: i32 = -1;
}

impl Default for ResourceBindingRequirements {
    fn default() -> Self {
        Self {
            backend_api: BackendApi::Unsupported,
            uniform_buffer_layout: Layout::Invalid,
            storage_buffer_layout: Layout::Invalid,
            separate_texture_and_sampler_binding: false,
            use_push_constants_for_intrinsic_constants: false,
            compute_uses_distinct_idx_ranges_for_textures: false,
            uniforms_set_idx: Self::UNASSIGNED,
            texture_sampler_set_idx: Self::UNASSIGNED,
            input_attachment_set_idx: Self::UNASSIGNED,
            intrinsic_buffer_binding: Self::UNASSIGNED,
            combined_uniform_buffer_binding: Self::UNASSIGNED,
            storage_buffer_binding: Self::UNASSIGNED,
            max_fallback_texture_size: Self::UNASSIGNED,
        }
    }
}

/// Constants matching `TextureFormat.h`, `ResourceTypes.h`, `Renderer.h`.
pub const TEXTURE_FORMAT_UNSUPPORTED: u8 = 0;
pub const TEXTURE_FORMAT_EXTERNAL: u8 = 46;
pub const TEXTURE_FORMAT_COUNT: u8 = 52;
pub const LOAD_OP_COUNT: u8 = 3;
pub const STORE_OP_COUNT: u8 = 2;
pub const NUM_RENDER_STEPS: u32 = 31;

/// Returns whether a `TextureFormat` discriminant has a depth channel (`kD16`, `kD32F`, `kD24_S8`, `kD32F_S8`).
pub const fn texture_format_has_depth(format: u8) -> bool {
    // 47=kS8, 48=kD16, 49=kD32F, 50=kD24_S8, 51=kD32F_S8
    matches!(format, 48..=51)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_snippet_id_fixed_blend_alignment() {
        assert_eq!(BUILTIN_CODE_SNIPPET_ID_COUNT, 87);
        assert_eq!(FIRST_FIXED_BLEND, 58);
        assert_eq!(
            BuiltInCodeSnippetID::from_fixed_blend(BlendMode::Clear),
            BuiltInCodeSnippetID::FixedBlendClear
        );
        assert_eq!(
            BuiltInCodeSnippetID::from_fixed_blend(BlendMode::Luminosity),
            BuiltInCodeSnippetID::FixedBlendLuminosity
        );
        assert_eq!(
            BuiltInCodeSnippetID::FixedBlendSrcOver.to_fixed_blend(),
            Some(BlendMode::SrcOver)
        );
        assert_eq!(BuiltInCodeSnippetID::SolidColorShader.to_fixed_blend(), None);
    }

    #[test]
    fn sampler_desc_bit_layout() {
        assert_eq!(SamplerDesc::IMMUTABLE_SAMPLER_INFO_SHIFT, 7);
        let dyn_s = SamplerDesc::default();
        assert!(!dyn_s.is_immutable());
        assert!(!dyn_s.uses_external_format());
        assert_eq!(dyn_s.span_len(), 1);

        let known_imm = SamplerDesc::new(0b10 << 7, 123, 0);
        assert!(known_imm.is_immutable());
        assert!(!known_imm.uses_external_format());
        assert_eq!(known_imm.span_len(), 2);

        let ext_imm = SamplerDesc::new(0b11 << 7, 123, 456);
        assert!(ext_imm.is_immutable());
        assert!(ext_imm.uses_external_format());
        assert_eq!(ext_imm.span_len(), 3);
    }

    #[test]
    fn uniform_offset_calculator_std140_and_std430() {
        let mut calc = UniformOffsetCalculator::for_top_level(Layout::Std140, 0);
        assert_eq!(calc.advance_offset(SkSLType::Float4, 0), 0);
        assert_eq!(calc.advance_offset(SkSLType::Float, 0), 16);
        assert_eq!(calc.advance_offset(SkSLType::Float2, 0), 24);
        assert_eq!(calc.advance_offset(SkSLType::Float3, 0), 32);
        assert_eq!(calc.advance_offset(SkSLType::Float, 0), 44); // float3 size=12 in std140
        assert_eq!(calc.size(), 48);

        let mut metal = UniformOffsetCalculator::for_top_level(Layout::Metal, 0);
        assert_eq!(metal.advance_offset(SkSLType::Float3, 0), 0);
        assert_eq!(metal.advance_offset(SkSLType::Float, 0), 16); // float3 size=16 in metal

        let mut std430 = UniformOffsetCalculator::for_struct(Layout::Std430);
        assert_eq!(std430.advance_offset(SkSLType::Float2, 0), 0);
        assert_eq!(std430.advance_offset(SkSLType::Float2x2, 0), 8);
        assert_eq!(std430.size(), 24);
    }

    #[test]
    fn known_rte_ranges() {
        assert!(is_skia_known_runtime_effect(500));
        assert!(is_skia_known_runtime_effect(528));
        assert!(!is_skia_known_runtime_effect(529));
        assert_eq!(known_rte_name(500), Some("$Invalid"));
        assert_eq!(known_rte_name(528), Some("$Overdraw"));
        assert!(is_viable_user_defined_known_runtime_effect(1000));
        assert!(!is_viable_user_defined_known_runtime_effect(1100));
        assert!(is_user_defined_runtime_effect(1100));
    }
}
