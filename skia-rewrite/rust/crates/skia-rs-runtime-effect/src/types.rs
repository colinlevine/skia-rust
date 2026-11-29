//! Shared ABI-compatible enums, bitflag constants, and `#[repr(C)]` FFI structs
//! mirroring Skia's `SkRuntimeEffect`, `SkKnownRuntimeEffects`, `SkSL`, and
//! `SkFlattenable` types.

/// Mirrors `SkRuntimeEffect::Uniform::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum UniformType {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Float2x2 = 4,
    Float3x3 = 5,
    Float4x4 = 6,
    Int = 7,
    Int2 = 8,
    Int3 = 9,
    Int4 = 10,
}

impl UniformType {
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Float2x2),
            5 => Some(Self::Float3x3),
            6 => Some(Self::Float4x4),
            7 => Some(Self::Int),
            8 => Some(Self::Int2),
            9 => Some(Self::Int3),
            10 => Some(Self::Int4),
            _ => None,
        }
    }
}

/// Mirrors `SkRuntimeEffect::Uniform::Flags`.
pub mod uniform_flags {
    pub const ARRAY: u32 = 0x1;
    pub const COLOR: u32 = 0x2;
    pub const VERTEX: u32 = 0x4;
    pub const FRAGMENT: u32 = 0x8;
    pub const HALF_PRECISION: u32 = 0x10;
}

/// Mirrors `SkRuntimeEffect::ChildType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ChildType {
    Shader = 0,
    ColorFilter = 1,
    Blender = 2,
}

impl ChildType {
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Shader),
            1 => Some(Self::ColorFilter),
            2 => Some(Self::Blender),
            _ => None,
        }
    }
}

/// Mirrors `SkRuntimeEffect::Flags`.
pub mod effect_flags {
    pub const USES_SAMPLE_COORDS: u32 = 0x001;
    pub const ALLOW_COLOR_FILTER: u32 = 0x002;
    pub const ALLOW_SHADER: u32 = 0x004;
    pub const ALLOW_BLENDER: u32 = 0x008;
    pub const SAMPLES_OUTSIDE_MAIN: u32 = 0x010;
    pub const USES_COLOR_TRANSFORM: u32 = 0x020;
    pub const ALWAYS_OPAQUE: u32 = 0x040;
    pub const ALPHA_UNCHANGED: u32 = 0x080;
    pub const DISABLE_OPTIMIZATION: u32 = 0x100;
}

/// Mirrors `SkSL::Version`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkSLVersion {
    V100 = 0,
    V300 = 1,
}

impl SkSLVersion {
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::V100),
            1 => Some(Self::V300),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::ProgramKind` (`int8_t`).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProgramKind {
    Fragment = 0,
    Vertex = 1,
    Compute = 2,
    GraphiteFragment = 3,
    GraphiteVertex = 4,
    RuntimeColorFilter = 5,
    RuntimeShader = 6,
    RuntimeBlender = 7,
    PrivateRuntimeColorFilter = 8,
    PrivateRuntimeShader = 9,
    PrivateRuntimeBlender = 10,
    MeshVertex = 11,
    MeshFragment = 12,
}

impl ProgramKind {
    pub const fn from_raw(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Fragment),
            1 => Some(Self::Vertex),
            2 => Some(Self::Compute),
            3 => Some(Self::GraphiteFragment),
            4 => Some(Self::GraphiteVertex),
            5 => Some(Self::RuntimeColorFilter),
            6 => Some(Self::RuntimeShader),
            7 => Some(Self::RuntimeBlender),
            8 => Some(Self::PrivateRuntimeColorFilter),
            9 => Some(Self::PrivateRuntimeShader),
            10 => Some(Self::PrivateRuntimeBlender),
            11 => Some(Self::MeshVertex),
            12 => Some(Self::MeshFragment),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::Type::TypeKind` (`int8_t`).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SkSLTypeKind {
    Array = 0,
    Atomic = 1,
    Generic = 2,
    Literal = 3,
    Matrix = 4,
    Other = 5,
    Sampler = 6,
    SeparateSampler = 7,
    Scalar = 8,
    Struct = 9,
    Texture = 10,
    Vector = 11,
    Void = 12,
    ColorFilter = 13,
    Shader = 14,
    Blender = 15,
}

impl SkSLTypeKind {
    pub const fn from_raw(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Array),
            1 => Some(Self::Atomic),
            2 => Some(Self::Generic),
            3 => Some(Self::Literal),
            4 => Some(Self::Matrix),
            5 => Some(Self::Other),
            6 => Some(Self::Sampler),
            7 => Some(Self::SeparateSampler),
            8 => Some(Self::Scalar),
            9 => Some(Self::Struct),
            10 => Some(Self::Texture),
            11 => Some(Self::Vector),
            12 => Some(Self::Void),
            13 => Some(Self::ColorFilter),
            14 => Some(Self::Shader),
            15 => Some(Self::Blender),
            _ => None,
        }
    }
}

/// Mirrors `SkSLType` (`char` / `int8_t`, 41 variants).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SkSLType {
    Void = 0,
    Bool = 1,
    Bool2 = 2,
    Bool3 = 3,
    Bool4 = 4,
    Short = 5,
    Short2 = 6,
    Short3 = 7,
    Short4 = 8,
    UShort = 9,
    UShort2 = 10,
    UShort3 = 11,
    UShort4 = 12,
    Float = 13,
    Float2 = 14,
    Float3 = 15,
    Float4 = 16,
    Float2x2 = 17,
    Float3x3 = 18,
    Float4x4 = 19,
    Half = 20,
    Half2 = 21,
    Half3 = 22,
    Half4 = 23,
    Half2x2 = 24,
    Half3x3 = 25,
    Half4x4 = 26,
    Int = 27,
    Int2 = 28,
    Int3 = 29,
    Int4 = 30,
    UInt = 31,
    UInt2 = 32,
    UInt3 = 33,
    UInt4 = 34,
    Texture2DSampler = 35,
    TextureExternalSampler = 36,
    Texture2DRectSampler = 37,
    Texture2D = 38,
    Sampler = 39,
    Input = 40,
}

impl SkSLType {
    pub const COUNT: usize = 41;

    pub const fn from_raw(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Void),
            1 => Some(Self::Bool),
            2 => Some(Self::Bool2),
            3 => Some(Self::Bool3),
            4 => Some(Self::Bool4),
            5 => Some(Self::Short),
            6 => Some(Self::Short2),
            7 => Some(Self::Short3),
            8 => Some(Self::Short4),
            9 => Some(Self::UShort),
            10 => Some(Self::UShort2),
            11 => Some(Self::UShort3),
            12 => Some(Self::UShort4),
            13 => Some(Self::Float),
            14 => Some(Self::Float2),
            15 => Some(Self::Float3),
            16 => Some(Self::Float4),
            17 => Some(Self::Float2x2),
            18 => Some(Self::Float3x3),
            19 => Some(Self::Float4x4),
            20 => Some(Self::Half),
            21 => Some(Self::Half2),
            22 => Some(Self::Half3),
            23 => Some(Self::Half4),
            24 => Some(Self::Half2x2),
            25 => Some(Self::Half3x3),
            26 => Some(Self::Half4x4),
            27 => Some(Self::Int),
            28 => Some(Self::Int2),
            29 => Some(Self::Int3),
            30 => Some(Self::Int4),
            31 => Some(Self::UInt),
            32 => Some(Self::UInt2),
            33 => Some(Self::UInt3),
            34 => Some(Self::UInt4),
            35 => Some(Self::Texture2DSampler),
            36 => Some(Self::TextureExternalSampler),
            37 => Some(Self::Texture2DRectSampler),
            38 => Some(Self::Texture2D),
            39 => Some(Self::Sampler),
            40 => Some(Self::Input),
            _ => None,
        }
    }
}

/// Mirrors `SkFlattenable::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FlattenableType {
    ColorFilter = 0,
    Blender = 1,
    Drawable = 2,
    DrawLooper = 3,
    ImageFilter = 4,
    MaskFilter = 5,
    PathEffect = 6,
    Shader = 7,
}

impl FlattenableType {
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::ColorFilter),
            1 => Some(Self::Blender),
            2 => Some(Self::Drawable),
            3 => Some(Self::DrawLooper),
            4 => Some(Self::ImageFilter),
            5 => Some(Self::MaskFilter),
            6 => Some(Self::PathEffect),
            7 => Some(Self::Shader),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::SampleUsage::Kind`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SampleUsageKind {
    None = 0,
    PassThrough = 1,
    UniformMatrix = 2,
    FragCoord = 3,
    Explicit = 4,
}

/// Mirrors `SkSL::LayoutFlag` relevant bits.
pub mod layout_flags {
    pub const NONE: i32 = 0;
    pub const COLOR: i32 = 1 << 3;
}

/// Mirrors `SkKnownRuntimeEffects` key allocation block constants.
pub mod stable_key_ranges {
    pub const SKIA_BUILT_IN_RESERVED_CNT: i32 = 500;
    pub const SKIA_KNOWN_RUNTIME_EFFECTS_RESERVED_CNT: i32 = 500;
    pub const USER_DEFINED_KNOWN_RUNTIME_EFFECTS_RESERVED_CNT: i32 = 100;

    pub const SKIA_KNOWN_RUNTIME_EFFECTS_START: i32 = SKIA_BUILT_IN_RESERVED_CNT;
    pub const SKIA_KNOWN_RUNTIME_EFFECTS_END: i32 =
        SKIA_KNOWN_RUNTIME_EFFECTS_START + SKIA_KNOWN_RUNTIME_EFFECTS_RESERVED_CNT;

    pub const USER_DEFINED_KNOWN_RUNTIME_EFFECTS_START: i32 = SKIA_KNOWN_RUNTIME_EFFECTS_END;
    pub const USER_DEFINED_KNOWN_RUNTIME_EFFECTS_END: i32 =
        USER_DEFINED_KNOWN_RUNTIME_EFFECTS_START + USER_DEFINED_KNOWN_RUNTIME_EFFECTS_RESERVED_CNT;

    pub const UNKNOWN_RUNTIME_EFFECT_ID_START: i32 = USER_DEFINED_KNOWN_RUNTIME_EFFECTS_END;
}

/// Mirrors `SkKnownRuntimeEffects::StableKey` (`uint32_t`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StableKey {
    Invalid = 500,
    Blur1D4 = 501,
    Blur1D8 = 502,
    Blur1D12 = 503,
    Blur1D16 = 504,
    Blur1D20 = 505,
    Blur1D28 = 506,
    Blur2D4 = 507,
    Blur2D8 = 508,
    Blur2D12 = 509,
    Blur2D16 = 510,
    Blur2D20 = 511,
    Blur2D28 = 512,
    Blend = 513,
    Decal = 514,
    Displacement = 515,
    Lighting = 516,
    LinearMorphology = 517,
    Magnifier = 518,
    MatrixConvUniforms = 519,
    MatrixConvTexSm = 520,
    MatrixConvTexLg = 521,
    Normal = 522,
    SparseMorphology = 523,
    Arithmetic = 524,
    HighContrast = 525,
    Lerp = 526,
    Luma = 527,
    Overdraw = 528,
}

impl StableKey {
    pub const START: u32 = Self::Invalid as u32;
    pub const LAST: u32 = Self::Overdraw as u32;
    pub const COUNT: usize = (Self::LAST - Self::START + 1) as usize;

    pub const BLUR_1D_BASE: u32 = Self::Blur1D4 as u32;
    pub const BLUR_2D_BASE: u32 = Self::Blur2D4 as u32;

    pub const fn from_raw(v: u32) -> Option<Self> {
        match v {
            500 => Some(Self::Invalid),
            501 => Some(Self::Blur1D4),
            502 => Some(Self::Blur1D8),
            503 => Some(Self::Blur1D12),
            504 => Some(Self::Blur1D16),
            505 => Some(Self::Blur1D20),
            506 => Some(Self::Blur1D28),
            507 => Some(Self::Blur2D4),
            508 => Some(Self::Blur2D8),
            509 => Some(Self::Blur2D12),
            510 => Some(Self::Blur2D16),
            511 => Some(Self::Blur2D20),
            512 => Some(Self::Blur2D28),
            513 => Some(Self::Blend),
            514 => Some(Self::Decal),
            515 => Some(Self::Displacement),
            516 => Some(Self::Lighting),
            517 => Some(Self::LinearMorphology),
            518 => Some(Self::Magnifier),
            519 => Some(Self::MatrixConvUniforms),
            520 => Some(Self::MatrixConvTexSm),
            521 => Some(Self::MatrixConvTexLg),
            522 => Some(Self::Normal),
            523 => Some(Self::SparseMorphology),
            524 => Some(Self::Arithmetic),
            525 => Some(Self::HighContrast),
            526 => Some(Self::Lerp),
            527 => Some(Self::Luma),
            528 => Some(Self::Overdraw),
            _ => None,
        }
    }
}

/// Kind of runtime effect factory to invoke for a known effect or target.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeEffectTarget {
    Shader = 0,
    ColorFilter = 1,
    Blender = 2,
}

impl RuntimeEffectTarget {
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Shader),
            1 => Some(Self::ColorFilter),
            2 => Some(Self::Blender),
            _ => None,
        }
    }
}

/// Error codes returned from `compute_effect_flags`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeEffectErrorCode {
    None = 0,
    ColorFilterMustTargetV100 = 1,
    MissingMainFunction = 2,
    InvalidProgramKind = 3,
}

/// FFI-safe representation of `SkRuntimeEffect::Options` hashable/compilation fields.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeEffectOptionsFfi {
    pub force_unoptimized: bool,
    pub allow_private_access: bool,
    pub stable_key: u32,
    pub max_version_allowed: i32,
}

/// FFI-safe representation of `SkSL::ProgramSettings` fields set by `SkRuntimeEffect::MakeSettings`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeProgramSettingsFfi {
    pub inline_threshold: i32,
    pub max_version_allowed: i32,
    pub force_no_inline: bool,
    pub optimize: bool,
    pub use_memory_pool: bool,
}

/// FFI-safe input for computing `SkRuntimeEffect::Uniform` metadata from an `SkSL::Variable`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeVarUniformInput {
    pub array_columns: i32,
    pub component_sksl_type: i8,
    pub is_array: bool,
    pub has_precision: bool,
    pub high_precision: bool,
    pub is_color: bool,
}

/// FFI-safe computed `SkRuntimeEffect::Uniform` layout/type metadata.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeUniformMeta {
    pub offset: usize,
    pub uniform_type: i32,
    pub count: i32,
    pub flags: u32,
    pub ok: bool,
}

/// FFI-safe input for `SkRuntimeEffect::MakeInternal` flag calculation & validation.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeEffectAnalysisInput {
    pub sample_coords_read: i32,
    pub sample_coords_write: i32,
    pub kind: i8,
    pub force_unoptimized: bool,
    pub can_draw_on_raster: bool,
    pub has_main: bool,
    pub calls_sample_outside_main: bool,
    pub returns_input_alpha: bool,
    pub calls_color_transform: bool,
    pub returns_opaque_color: bool,
}

/// FFI-safe result from `compute_effect_flags`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeEffectFlagsResult {
    pub flags: u32,
    pub error_code: i32,
    pub ok: bool,
}

/// FFI-safe view of a byte slice (non-owning).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeStrView {
    pub data: *const u8,
    pub len: usize,
}

/// FFI-safe descriptor for an `SkRuntimeEffect::Child` (name + type).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeChildDesc {
    pub name_data: *const u8,
    pub name_len: usize,
    pub child_type: i32,
}

/// FFI-safe 2D float rectangle mirroring `SkRect`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RuntimeRectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// FFI-safe 2D integer rectangle mirroring `SkIRect`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// FFI-safe 2D integer size mirroring `SkISize`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeISize {
    pub width: i32,
    pub height: i32,
}

/// Decision returned for `SkColorFilters::Lerp`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LerpDecision {
    ReturnNull = 0,
    ReturnCf0 = 1,
    ReturnCf1 = 2,
    MakeLerpEffect = 3,
}

/// Mirrors `SkPicturePriv::Version` milestones relevant to runtime effects.
pub mod picture_versions {
    pub const NO_SHADER_LOCAL_MATRIX: u32 = 94;
    pub const RUNTIME_IMAGE_FILTER_SAMPLE_RADIUS: u32 = 97;
    pub const SERIALIZE_STABLE_KEYS: u32 = 108;
    pub const RUNTIME_IMAGE_FILTER_RESTRICTED_OUTPUT: u32 = 110;
}

/// Mirrors `SkSL::kDefaultInlineThreshold`.
pub const DEFAULT_INLINE_THRESHOLD: i32 = 50;

/// Mirrors `SkOverdrawColorFilter::kNumColors`.
pub const OVERDRAW_NUM_COLORS: usize = 6;
