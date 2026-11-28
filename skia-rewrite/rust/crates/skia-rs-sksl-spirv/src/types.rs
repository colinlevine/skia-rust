//! Shared SkSL IR types, enums, flags, layout structs, `MemoryLayout`, and
//! `SkiaTHashSet` (matching `skia_private::THashSet<SpvCapability>` iteration order).

use std::collections::HashMap;

use crate::spirv_defs::spv_dim;

pub const INVALID_ID: u32 = u32::MAX;
pub const UNSIZED_ARRAY: i32 = -1;
pub const UNSPECIALIZED: i32 = -1;

pub type TypeId = u32;
pub type VarId = u32;
pub type FuncId = u32;
pub type ExprId = u32;
pub type StmtId = u32;

/// `SkSL::ProgramKind` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    pub fn from_i8(v: i8) -> Option<Self> {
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

    #[inline]
    pub const fn is_fragment(self) -> bool {
        matches!(self, Self::Fragment | Self::GraphiteFragment)
    }

    #[inline]
    pub const fn is_vertex(self) -> bool {
        matches!(self, Self::Vertex | Self::GraphiteVertex)
    }

    #[inline]
    pub const fn is_compute(self) -> bool {
        matches!(self, Self::Compute)
    }
}

/// `SkSL::OperatorKind` (`uint8_t`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperatorKind {
    Plus = 0,
    Minus = 1,
    Star = 2,
    Slash = 3,
    Percent = 4,
    Shl = 5,
    Shr = 6,
    LogicalNot = 7,
    LogicalAnd = 8,
    LogicalOr = 9,
    LogicalXor = 10,
    BitwiseNot = 11,
    BitwiseAnd = 12,
    BitwiseOr = 13,
    BitwiseXor = 14,
    Eq = 15,
    EqEq = 16,
    Neq = 17,
    Lt = 18,
    Gt = 19,
    LtEq = 20,
    GtEq = 21,
    PlusEq = 22,
    MinusEq = 23,
    StarEq = 24,
    SlashEq = 25,
    PercentEq = 26,
    ShlEq = 27,
    ShrEq = 28,
    BitwiseAndEq = 29,
    BitwiseOrEq = 30,
    BitwiseXorEq = 31,
    PlusPlus = 32,
    MinusMinus = 33,
    Comma = 34,
}

impl OperatorKind {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Plus),
            1 => Some(Self::Minus),
            2 => Some(Self::Star),
            3 => Some(Self::Slash),
            4 => Some(Self::Percent),
            5 => Some(Self::Shl),
            6 => Some(Self::Shr),
            7 => Some(Self::LogicalNot),
            8 => Some(Self::LogicalAnd),
            9 => Some(Self::LogicalOr),
            10 => Some(Self::LogicalXor),
            11 => Some(Self::BitwiseNot),
            12 => Some(Self::BitwiseAnd),
            13 => Some(Self::BitwiseOr),
            14 => Some(Self::BitwiseXor),
            15 => Some(Self::Eq),
            16 => Some(Self::EqEq),
            17 => Some(Self::Neq),
            18 => Some(Self::Lt),
            19 => Some(Self::Gt),
            20 => Some(Self::LtEq),
            21 => Some(Self::GtEq),
            22 => Some(Self::PlusEq),
            23 => Some(Self::MinusEq),
            24 => Some(Self::StarEq),
            25 => Some(Self::SlashEq),
            26 => Some(Self::PercentEq),
            27 => Some(Self::ShlEq),
            28 => Some(Self::ShrEq),
            29 => Some(Self::BitwiseAndEq),
            30 => Some(Self::BitwiseOrEq),
            31 => Some(Self::BitwiseXorEq),
            32 => Some(Self::PlusPlus),
            33 => Some(Self::MinusMinus),
            34 => Some(Self::Comma),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_assignment(self) -> bool {
        matches!(
            self,
            Self::Eq
                | Self::PlusEq
                | Self::MinusEq
                | Self::StarEq
                | Self::SlashEq
                | Self::PercentEq
                | Self::ShlEq
                | Self::ShrEq
                | Self::BitwiseAndEq
                | Self::BitwiseOrEq
                | Self::BitwiseXorEq
        )
    }

    #[inline]
    pub const fn remove_assignment(self) -> Self {
        match self {
            Self::PlusEq => Self::Plus,
            Self::MinusEq => Self::Minus,
            Self::StarEq => Self::Star,
            Self::SlashEq => Self::Slash,
            Self::PercentEq => Self::Percent,
            Self::ShlEq => Self::Shl,
            Self::ShrEq => Self::Shr,
            Self::BitwiseAndEq => Self::BitwiseAnd,
            Self::BitwiseOrEq => Self::BitwiseOr,
            Self::BitwiseXorEq => Self::BitwiseXor,
            other => other,
        }
    }
}

/// `SkSL::IntrinsicKind` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntrinsicKind {
    NotIntrinsic = -1,
    Abs = 0,
    Acosh = 1,
    Acos = 2,
    All = 3,
    Any = 4,
    Asinh = 5,
    Asin = 6,
    Atanh = 7,
    Atan = 8,
    AtomicAdd = 9,
    AtomicLoad = 10,
    AtomicMax = 11,
    AtomicMin = 12,
    AtomicStore = 13,
    BitCount = 14,
    Ceil = 15,
    Clamp = 16,
    Cosh = 17,
    Cos = 18,
    Cross = 19,
    Degrees = 20,
    Determinant = 21,
    DFdx = 22,
    DFdy = 23,
    Distance = 24,
    Dot = 25,
    Equal = 26,
    Eval = 27,
    Exp2 = 28,
    Exp = 29,
    Faceforward = 30,
    FindLSB = 31,
    FindMSB = 32,
    FloatBitsToInt = 33,
    FloatBitsToUint = 34,
    Floor = 35,
    Fma = 36,
    Fract = 37,
    Frexp = 38,
    FromLinearSrgb = 39,
    Fwidth = 40,
    GreaterThanEqual = 41,
    GreaterThan = 42,
    IntBitsToFloat = 43,
    Inversesqrt = 44,
    Inverse = 45,
    Isinf = 46,
    Isnan = 47,
    Ldexp = 48,
    Length = 49,
    LessThanEqual = 50,
    LessThan = 51,
    Log2 = 52,
    Log = 53,
    MatrixCompMult = 54,
    MatrixInverse = 55,
    Max = 56,
    Min = 57,
    Mix = 58,
    Modf = 59,
    Mod = 60,
    Normalize = 61,
    NotEqual = 62,
    Not = 63,
    OuterProduct = 64,
    PackHalf2x16 = 65,
    PackSnorm2x16 = 66,
    PackSnorm4x8 = 67,
    PackUnorm2x16 = 68,
    PackUnorm4x8 = 69,
    Pow = 70,
    Radians = 71,
    Reflect = 72,
    Refract = 73,
    RoundEven = 74,
    Round = 75,
    Sample = 76,
    SampleGrad = 77,
    SampleLod = 78,
    Saturate = 79,
    Sign = 80,
    Sinh = 81,
    Sin = 82,
    Smoothstep = 83,
    Sqrt = 84,
    Step = 85,
    StorageBarrier = 86,
    SubgroupAdd = 87,
    SubgroupAll = 88,
    SubgroupAny = 89,
    SubgroupBallot = 90,
    SubgroupBroadcast = 91,
    SubgroupBroadcastFirst = 92,
    SubgroupExclusiveAdd = 93,
    SubgroupInclusiveAdd = 94,
    SubgroupMax = 95,
    SubgroupMin = 96,
    SubgroupShuffle = 97,
    SubpassLoad = 98,
    Tanh = 99,
    Tan = 100,
    TextureHeight = 101,
    TextureRead = 102,
    TextureSize = 103,
    TextureWidth = 104,
    TextureWrite = 105,
    ToLinearSrgb = 106,
    Transpose = 107,
    Trunc = 108,
    UintBitsToFloat = 109,
    UnpackHalf2x16 = 110,
    UnpackSnorm2x16 = 111,
    UnpackSnorm4x8 = 112,
    UnpackUnorm2x16 = 113,
    UnpackUnorm4x8 = 114,
    WorkgroupBarrier = 115,
    WorkgroupUniformLoad = 116,
}

impl IntrinsicKind {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Abs,
            1 => Self::Acosh,
            2 => Self::Acos,
            3 => Self::All,
            4 => Self::Any,
            5 => Self::Asinh,
            6 => Self::Asin,
            7 => Self::Atanh,
            8 => Self::Atan,
            9 => Self::AtomicAdd,
            10 => Self::AtomicLoad,
            11 => Self::AtomicMax,
            12 => Self::AtomicMin,
            13 => Self::AtomicStore,
            14 => Self::BitCount,
            15 => Self::Ceil,
            16 => Self::Clamp,
            17 => Self::Cosh,
            18 => Self::Cos,
            19 => Self::Cross,
            20 => Self::Degrees,
            21 => Self::Determinant,
            22 => Self::DFdx,
            23 => Self::DFdy,
            24 => Self::Distance,
            25 => Self::Dot,
            26 => Self::Equal,
            27 => Self::Eval,
            28 => Self::Exp2,
            29 => Self::Exp,
            30 => Self::Faceforward,
            31 => Self::FindLSB,
            32 => Self::FindMSB,
            33 => Self::FloatBitsToInt,
            34 => Self::FloatBitsToUint,
            35 => Self::Floor,
            36 => Self::Fma,
            37 => Self::Fract,
            38 => Self::Frexp,
            39 => Self::FromLinearSrgb,
            40 => Self::Fwidth,
            41 => Self::GreaterThanEqual,
            42 => Self::GreaterThan,
            43 => Self::IntBitsToFloat,
            44 => Self::Inversesqrt,
            45 => Self::Inverse,
            46 => Self::Isinf,
            47 => Self::Isnan,
            48 => Self::Ldexp,
            49 => Self::Length,
            50 => Self::LessThanEqual,
            51 => Self::LessThan,
            52 => Self::Log2,
            53 => Self::Log,
            54 => Self::MatrixCompMult,
            55 => Self::MatrixInverse,
            56 => Self::Max,
            57 => Self::Min,
            58 => Self::Mix,
            59 => Self::Modf,
            60 => Self::Mod,
            61 => Self::Normalize,
            62 => Self::NotEqual,
            63 => Self::Not,
            64 => Self::OuterProduct,
            65 => Self::PackHalf2x16,
            66 => Self::PackSnorm2x16,
            67 => Self::PackSnorm4x8,
            68 => Self::PackUnorm2x16,
            69 => Self::PackUnorm4x8,
            70 => Self::Pow,
            71 => Self::Radians,
            72 => Self::Reflect,
            73 => Self::Refract,
            74 => Self::RoundEven,
            75 => Self::Round,
            76 => Self::Sample,
            77 => Self::SampleGrad,
            78 => Self::SampleLod,
            79 => Self::Saturate,
            80 => Self::Sign,
            81 => Self::Sinh,
            82 => Self::Sin,
            83 => Self::Smoothstep,
            84 => Self::Sqrt,
            85 => Self::Step,
            86 => Self::StorageBarrier,
            87 => Self::SubgroupAdd,
            88 => Self::SubgroupAll,
            89 => Self::SubgroupAny,
            90 => Self::SubgroupBallot,
            91 => Self::SubgroupBroadcast,
            92 => Self::SubgroupBroadcastFirst,
            93 => Self::SubgroupExclusiveAdd,
            94 => Self::SubgroupInclusiveAdd,
            95 => Self::SubgroupMax,
            96 => Self::SubgroupMin,
            97 => Self::SubgroupShuffle,
            98 => Self::SubpassLoad,
            99 => Self::Tanh,
            100 => Self::Tan,
            101 => Self::TextureHeight,
            102 => Self::TextureRead,
            103 => Self::TextureSize,
            104 => Self::TextureWidth,
            105 => Self::TextureWrite,
            106 => Self::ToLinearSrgb,
            107 => Self::Transpose,
            108 => Self::Trunc,
            109 => Self::UintBitsToFloat,
            110 => Self::UnpackHalf2x16,
            111 => Self::UnpackSnorm2x16,
            112 => Self::UnpackSnorm4x8,
            113 => Self::UnpackUnorm2x16,
            114 => Self::UnpackUnorm4x8,
            115 => Self::WorkgroupBarrier,
            116 => Self::WorkgroupUniformLoad,
            _ => Self::NotIntrinsic,
        }
    }

    #[inline]
    pub const fn is_intrinsic(self) -> bool {
        !matches!(self, Self::NotIntrinsic)
    }

    #[inline]
    pub const fn is_subgroup_intrinsic(self) -> bool {
        matches!(
            self,
            Self::SubgroupAdd
                | Self::SubgroupAll
                | Self::SubgroupAny
                | Self::SubgroupBallot
                | Self::SubgroupBroadcast
                | Self::SubgroupBroadcastFirst
                | Self::SubgroupExclusiveAdd
                | Self::SubgroupInclusiveAdd
                | Self::SubgroupMax
                | Self::SubgroupMin
                | Self::SubgroupShuffle
        )
    }
}

/// `SkSL::Type::TypeKind` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind {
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

impl TypeKind {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Array,
            1 => Self::Atomic,
            2 => Self::Generic,
            3 => Self::Literal,
            4 => Self::Matrix,
            5 => Self::Other,
            6 => Self::Sampler,
            7 => Self::SeparateSampler,
            8 => Self::Scalar,
            9 => Self::Struct,
            10 => Self::Texture,
            11 => Self::Vector,
            12 => Self::Void,
            13 => Self::ColorFilter,
            14 => Self::Shader,
            15 => Self::Blender,
            _ => Self::Other,
        }
    }
}

/// `SkSL::Type::NumberKind` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NumberKind {
    Float = 0,
    Signed = 1,
    Unsigned = 2,
    Boolean = 3,
    Nonnumeric = 4,
}

impl NumberKind {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Float,
            1 => Self::Signed,
            2 => Self::Unsigned,
            3 => Self::Boolean,
            _ => Self::Nonnumeric,
        }
    }
}

/// `SkSL::Type::TextureAccess` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureAccess {
    Sample = 0,
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

impl TextureAccess {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Sample,
            1 => Self::Read,
            2 => Self::Write,
            3 => Self::ReadWrite,
            _ => Self::Sample,
        }
    }
}

/// `SkSL::VariableStorage` (`int8_t`).
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

impl VariableStorage {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Global,
            1 => Self::InterfaceBlock,
            2 => Self::Local,
            3 => Self::Parameter,
            _ => Self::Local,
        }
    }
}

/// `SkSL::ModifierFlag` bit constants.
pub mod modifier_flag {
    pub const NONE: i32 = 0;
    pub const FLAT: i32 = 1 << 0;
    pub const NO_PERSPECTIVE: i32 = 1 << 1;
    pub const CONST: i32 = 1 << 2;
    pub const UNIFORM: i32 = 1 << 3;
    pub const IN: i32 = 1 << 4;
    pub const OUT: i32 = 1 << 5;
    pub const HIGHP: i32 = 1 << 6;
    pub const MEDIUMP: i32 = 1 << 7;
    pub const LOWP: i32 = 1 << 8;
    pub const READ_ONLY: i32 = 1 << 9;
    pub const WRITE_ONLY: i32 = 1 << 10;
    pub const BUFFER: i32 = 1 << 11;
    pub const PIXEL_LOCAL: i32 = 1 << 12;
    pub const WORKGROUP: i32 = 1 << 13;
    pub const EXPORT: i32 = 1 << 14;
    pub const ES3: i32 = 1 << 15;
    pub const PURE: i32 = 1 << 16;
    pub const INLINE: i32 = 1 << 17;
    pub const NO_INLINE: i32 = 1 << 18;
}

/// `SkSL::LayoutFlag` bit constants.
pub mod layout_flag {
    pub const NONE: i32 = 0;
    pub const ORIGIN_UPPER_LEFT: i32 = 1 << 0;
    pub const PUSH_CONSTANT: i32 = 1 << 1;
    pub const BLEND_SUPPORT_ALL_EQUATIONS: i32 = 1 << 2;
    pub const COLOR: i32 = 1 << 3;
    pub const LOCATION: i32 = 1 << 4;
    pub const OFFSET: i32 = 1 << 5;
    pub const BINDING: i32 = 1 << 6;
    pub const TEXTURE: i32 = 1 << 7;
    pub const SAMPLER: i32 = 1 << 8;
    pub const INDEX: i32 = 1 << 9;
    pub const SET: i32 = 1 << 10;
    pub const BUILTIN: i32 = 1 << 11;
    pub const INPUT_ATTACHMENT_INDEX: i32 = 1 << 12;
    pub const VULKAN: i32 = 1 << 13;
    pub const METAL: i32 = 1 << 14;
    pub const WEBGPU: i32 = 1 << 15;
    pub const DIRECT3D: i32 = 1 << 16;
    pub const ALL_BACKENDS: i32 = VULKAN | METAL | WEBGPU | DIRECT3D;
    pub const RGBA8: i32 = 1 << 17;
    pub const RGBA32F: i32 = 1 << 18;
    pub const R32F: i32 = 1 << 19;
    pub const ALL_PIXEL_FORMATS: i32 = RGBA8 | RGBA32F | R32F;
    pub const LOCAL_SIZE_X: i32 = 1 << 20;
    pub const LOCAL_SIZE_Y: i32 = 1 << 21;
    pub const LOCAL_SIZE_Z: i32 = 1 << 22;
}

/// `SkSL::MemoryLayout::Standard` (std140 and std430 are used by SPIR-V).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryLayoutStandard {
    Std140 = 0,
    Std430 = 1,
    Metal = 2,
    WgslUniformBase = 3,
    WgslUniformEnableF16 = 4,
    WgslStorageBase = 5,
    WgslStorageEnableF16 = 6,
}

/// Source position (`start_offset < 0` represents an invalid `SkSL::Position()`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub start_offset: i32,
    pub end_offset: i32,
}

impl Position {
    #[inline]
    pub const fn invalid() -> Self {
        Self {
            start_offset: -1,
            end_offset: 0,
        }
    }

    #[inline]
    pub const fn range(start: i32, end: i32) -> Self {
        Self {
            start_offset: start,
            end_offset: end,
        }
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.start_offset >= 0
    }
}

/// `SkSL::Layout` (exact `#[repr(C)]` FFI layout).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub flags: i32,
    pub location: i32,
    pub offset: i32,
    pub binding: i32,
    pub texture: i32,
    pub sampler: i32,
    pub index: i32,
    pub set: i32,
    pub builtin: i32,
    pub input_attachment_index: i32,
    pub local_size_x: i32,
    pub local_size_y: i32,
    pub local_size_z: i32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            flags: layout_flag::NONE,
            location: -1,
            offset: -1,
            binding: -1,
            texture: -1,
            sampler: -1,
            index: -1,
            set: -1,
            builtin: -1,
            input_attachment_index: -1,
            local_size_x: -1,
            local_size_y: -1,
            local_size_z: -1,
        }
    }
}

/// Caps subset consumed by SPIR-V code generation (`#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SpirvCaps {
    pub force_std430_array_layout: bool,
    pub subgroup_support: bool,
    pub cannot_use_relaxed_precision_on_image_sample: bool,
    pub dual_source_blending_support: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub must_declare_fragment_front_facing: bool,
    pub subgroup_maximal_reconvergence: bool,
    pub _pad: u8,
}

/// Program config / settings / interface flags consumed by SPIR-V codegen (`#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SpirvSettings {
    pub rt_flip_offset: i32,
    pub rt_flip_binding: i32,
    pub rt_flip_set: i32,
    pub default_uniform_set: i32,
    pub default_uniform_binding: i32,
    pub kind: i8,
    pub rt_flip_uniform: u8,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub force_no_rt_flip: bool,
    pub use_vulkan_push_constants_for_ganesh_rt_adjust: bool,
    pub _pad: [u8; 2],
}

impl Default for SpirvSettings {
    fn default() -> Self {
        Self {
            rt_flip_offset: -1,
            rt_flip_binding: -1,
            rt_flip_set: -1,
            default_uniform_set: 0,
            default_uniform_binding: 0,
            kind: ProgramKind::Fragment as i8,
            rt_flip_uniform: 0,
            force_high_precision: false,
            sharpen_textures: false,
            force_no_rt_flip: false,
            use_vulkan_push_constants_for_ganesh_rt_adjust: false,
            _pad: [0; 2],
        }
    }
}

/// Pre-registered builtin `TypeId`s (`#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct BuiltinTypeIds {
    pub void_ty: TypeId,
    pub bool_ty: TypeId,
    pub bool2_ty: TypeId,
    pub bool3_ty: TypeId,
    pub bool4_ty: TypeId,
    pub int_ty: TypeId,
    pub int2_ty: TypeId,
    pub int3_ty: TypeId,
    pub int4_ty: TypeId,
    pub short_ty: TypeId,
    pub short2_ty: TypeId,
    pub short3_ty: TypeId,
    pub short4_ty: TypeId,
    pub uint_ty: TypeId,
    pub uint2_ty: TypeId,
    pub uint3_ty: TypeId,
    pub uint4_ty: TypeId,
    pub ushort_ty: TypeId,
    pub ushort2_ty: TypeId,
    pub ushort3_ty: TypeId,
    pub ushort4_ty: TypeId,
    pub float_ty: TypeId,
    pub float2_ty: TypeId,
    pub float3_ty: TypeId,
    pub float4_ty: TypeId,
    pub half_ty: TypeId,
    pub half2_ty: TypeId,
    pub half3_ty: TypeId,
    pub half4_ty: TypeId,
    pub sampler_ty: TypeId,
    pub atomic_uint_ty: TypeId,
}

impl Default for BuiltinTypeIds {
    fn default() -> Self {
        Self {
            void_ty: INVALID_ID,
            bool_ty: INVALID_ID,
            bool2_ty: INVALID_ID,
            bool3_ty: INVALID_ID,
            bool4_ty: INVALID_ID,
            int_ty: INVALID_ID,
            int2_ty: INVALID_ID,
            int3_ty: INVALID_ID,
            int4_ty: INVALID_ID,
            short_ty: INVALID_ID,
            short2_ty: INVALID_ID,
            short3_ty: INVALID_ID,
            short4_ty: INVALID_ID,
            uint_ty: INVALID_ID,
            uint2_ty: INVALID_ID,
            uint3_ty: INVALID_ID,
            uint4_ty: INVALID_ID,
            ushort_ty: INVALID_ID,
            ushort2_ty: INVALID_ID,
            ushort3_ty: INVALID_ID,
            ushort4_ty: INVALID_ID,
            float_ty: INVALID_ID,
            float2_ty: INVALID_ID,
            float3_ty: INVALID_ID,
            float4_ty: INVALID_ID,
            half_ty: INVALID_ID,
            half2_ty: INVALID_ID,
            half3_ty: INVALID_ID,
            half4_ty: INVALID_ID,
            sampler_ty: INVALID_ID,
            atomic_uint_ty: INVALID_ID,
        }
    }
}

/// Struct field IR descriptor.
#[derive(Debug, Clone)]
pub struct FieldIr {
    pub pos: Position,
    pub name: String,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub type_id: TypeId,
}

/// Type IR descriptor.
#[derive(Debug, Clone)]
pub struct TypeIr {
    pub pos: Position,
    pub name: String,
    pub display_name: String,
    pub resolved_type: TypeId,
    pub component_type: TypeId,
    pub texture_type: TypeId,
    pub columns: i32,
    pub rows: i32,
    pub bit_width: i32,
    pub dimensions: i32,
    pub type_kind: TypeKind,
    pub number_kind: NumberKind,
    pub texture_access: TextureAccess,
    pub is_depth: bool,
    pub is_arrayed_texture: bool,
    pub is_multisampled: bool,
    pub fields: Vec<FieldIr>,
}

impl TypeIr {
    #[inline]
    pub fn is_void(&self) -> bool {
        self.type_kind == TypeKind::Void
    }

    #[inline]
    pub fn is_scalar(&self) -> bool {
        matches!(self.type_kind, TypeKind::Scalar | TypeKind::Literal)
    }

    #[inline]
    pub fn is_vector(&self) -> bool {
        self.type_kind == TypeKind::Vector
    }

    #[inline]
    pub fn is_matrix(&self) -> bool {
        self.type_kind == TypeKind::Matrix
    }

    #[inline]
    pub fn is_array(&self) -> bool {
        self.type_kind == TypeKind::Array
    }

    #[inline]
    pub fn is_unsized_array(&self) -> bool {
        self.type_kind == TypeKind::Array && self.columns == UNSIZED_ARRAY
    }

    #[inline]
    pub fn is_struct(&self) -> bool {
        self.type_kind == TypeKind::Struct
    }

    #[inline]
    pub fn is_sampler(&self) -> bool {
        self.type_kind == TypeKind::Sampler
    }

    #[inline]
    pub fn is_atomic(&self) -> bool {
        self.type_kind == TypeKind::Atomic
    }

    #[inline]
    pub fn is_boolean(&self) -> bool {
        self.number_kind == NumberKind::Boolean
    }

    #[inline]
    pub fn is_float(&self) -> bool {
        self.number_kind == NumberKind::Float
    }

    #[inline]
    pub fn is_signed(&self) -> bool {
        self.number_kind == NumberKind::Signed
    }

    #[inline]
    pub fn is_unsigned(&self) -> bool {
        self.number_kind == NumberKind::Unsigned
    }

    #[inline]
    pub fn is_number(&self) -> bool {
        matches!(
            self.number_kind,
            NumberKind::Float | NumberKind::Signed | NumberKind::Unsigned
        )
    }

    #[inline]
    pub fn high_precision(&self) -> bool {
        self.bit_width >= 32
    }

    #[inline]
    pub fn is_read_only_texture(&self) -> bool {
        self.type_kind == TypeKind::Texture
            && self.dimensions != spv_dim::DIM_SUBPASS_DATA
            && self.texture_access == TextureAccess::Read
    }
}

/// Variable IR descriptor.
#[derive(Debug, Clone)]
pub struct VarIr {
    pub pos: Position,
    pub name: String,
    pub layout: Layout,
    pub type_id: TypeId,
    pub modifier_flags: i32,
    pub storage: VariableStorage,
    pub is_builtin: bool,
}

/// Function declaration IR descriptor.
#[derive(Debug, Clone)]
pub struct FuncDeclIr {
    pub pos: Position,
    pub name: String,
    pub mangled_name: String,
    pub description: String,
    pub return_type: TypeId,
    pub params: Vec<VarId>,
    pub intrinsic_kind: IntrinsicKind,
    pub is_main: bool,
    pub has_definition: bool,
}

/// Expression IR node.
#[derive(Debug, Clone)]
pub enum ExprNode {
    Binary {
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
    },
    ConstructorArrayCast {
        arg: ExprId,
    },
    ConstructorArray {
        args: Vec<ExprId>,
    },
    ConstructorStruct {
        args: Vec<ExprId>,
    },
    ConstructorDiagonalMatrix {
        arg: ExprId,
    },
    ConstructorMatrixResize {
        arg: ExprId,
    },
    ConstructorScalarCast {
        arg: ExprId,
    },
    ConstructorSplat {
        arg: ExprId,
    },
    ConstructorCompound {
        args: Vec<ExprId>,
    },
    ConstructorCompoundCast {
        arg: ExprId,
    },
    Empty,
    FieldAccess {
        base: ExprId,
        field_index: i32,
    },
    FunctionCall {
        func: FuncId,
        args: Vec<ExprId>,
    },
    Literal {
        value: f64,
    },
    Prefix {
        op: OperatorKind,
        operand: ExprId,
    },
    Postfix {
        op: OperatorKind,
        operand: ExprId,
    },
    Swizzle {
        base: ExprId,
        components: Vec<i8>,
    },
    VariableReference {
        var: VarId,
        /// If `ConstantFolder::GetConstantValueOrNull(ref)` returned a non-null expression,
        /// its lowered `ExprId`; otherwise `INVALID_ID`.
        const_value_expr: ExprId,
    },
    Ternary {
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
    },
    Index {
        base: ExprId,
        index: ExprId,
    },
}

#[derive(Debug, Clone)]
pub struct ExprIr {
    pub pos: Position,
    pub type_id: TypeId,
    pub is_compile_time_constant: bool,
    pub has_constant_value: bool,
    pub has_const_int: bool,
    pub const_int_value: i64,
    pub node: ExprNode,
}

#[derive(Debug, Clone)]
pub struct SwitchCaseIr {
    pub value: i64,
    pub stmt: StmtId,
    pub is_default: bool,
}

/// Statement IR node.
#[derive(Debug, Clone)]
pub enum StmtNode {
    Nop,
    Block {
        children: Vec<StmtId>,
    },
    Expression {
        expr: ExprId,
    },
    Return {
        expr: Option<ExprId>,
    },
    VarDeclaration {
        var: VarId,
        value: Option<ExprId>,
    },
    If {
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
    },
    For {
        initializer: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        statement: StmtId,
    },
    Do {
        statement: StmtId,
        test: ExprId,
    },
    Switch {
        value: ExprId,
        cases: Vec<SwitchCaseIr>,
    },
    Break,
    Continue,
    Discard,
}

#[derive(Debug, Clone)]
pub struct StmtIr {
    pub pos: Position,
    pub is_empty: bool,
    pub node: StmtNode,
}

/// Top-level program element IR.
#[derive(Debug, Clone)]
pub enum ProgramElementIr {
    Extension {
        name: String,
    },
    Function {
        func: FuncId,
        body: StmtId,
    },
    GlobalVar {
        pos: Position,
        var_decl: StmtId,
    },
    InterfaceBlock {
        pos: Position,
        var: VarId,
    },
    Modifiers {
        layout: Layout,
    },
    Other,
}

/// Single parameter specialization mapping (`param_var -> specialized_expr`).
#[derive(Debug, Clone)]
pub struct SpecParamMapping {
    pub param_var: VarId,
    pub expr_id: ExprId,
    pub expr_description: String,
}

/// One specialization instantiation of a function.
#[derive(Debug, Clone, Default)]
pub struct FunctionSpecialization {
    /// Parameter mappings in declaration parameter order.
    pub mappings: Vec<SpecParamMapping>,
}

/// Complete lowered SkSL program arena consumed by SPIR-V codegen.
#[derive(Debug, Clone, Default)]
pub struct ProgramIr {
    pub builtins: BuiltinTypeIds,
    pub types: Vec<TypeIr>,
    pub vars: Vec<VarIr>,
    pub funcs: Vec<FuncDeclIr>,
    pub exprs: Vec<ExprIr>,
    pub stmts: Vec<StmtIr>,
    pub elements: Vec<ProgramElementIr>,

    /// Builtin global variables (if present in the program's symbol table).
    pub builtin_frag_color_var: Option<VarId>,
    pub builtin_frag_coord_var: Option<VarId>,
    pub builtin_clockwise_var: Option<VarId>,
    pub builtin_secondary_frag_color_var: Option<VarId>,
    /// Builtin `sk_Clockwise` `VarDeclaration` statement (for `fMustDeclareFragmentFrontFacing`).
    pub builtin_clockwise_decl: Option<StmtId>,

    /// Specialization map: `FuncId -> Vec<FunctionSpecialization>`.
    /// Presence with an empty `Vec` means the function requires specialization but has 0 reachable
    /// call sites (so it must be omitted from codegen).
    pub specialization_map: HashMap<FuncId, Vec<FunctionSpecialization>>,
    /// Specialized call map: `(call_expr_id, parent_spec_index) -> target_spec_index`.
    pub specialized_call_map: HashMap<(ExprId, i32), i32>,
}

impl ProgramIr {
    #[inline]
    pub fn ty(&self, id: TypeId) -> &TypeIr {
        &self.types[id as usize]
    }

    #[inline]
    pub fn var(&self, id: VarId) -> &VarIr {
        &self.vars[id as usize]
    }

    #[inline]
    pub fn func(&self, id: FuncId) -> &FuncDeclIr {
        &self.funcs[id as usize]
    }

    #[inline]
    pub fn expr(&self, id: ExprId) -> &ExprIr {
        &self.exprs[id as usize]
    }

    #[inline]
    pub fn stmt(&self, id: StmtId) -> &StmtIr {
        &self.stmts[id as usize]
    }

    #[inline]
    pub fn resolve_type(&self, id: TypeId) -> TypeId {
        let r = self.ty(id).resolved_type;
        if r != INVALID_ID {
            r
        } else {
            id
        }
    }

    #[inline]
    pub fn types_match_exact(&self, a: TypeId, b: TypeId) -> bool {
        self.resolve_type(a) == self.resolve_type(b)
    }

    #[inline]
    pub fn component_type_id(&self, id: TypeId) -> TypeId {
        let c = self.ty(id).component_type;
        if c != INVALID_ID {
            c
        } else {
            id
        }
    }

    #[inline]
    pub fn has_precision(&self, id: TypeId) -> bool {
        let t = self.ty(id);
        let comp = self.ty(self.component_type_id(id));
        comp.is_number() || t.is_sampler()
    }

    #[inline]
    pub fn to_compound(&self, scalar_id: TypeId, columns: i32) -> TypeId {
        let resolved = self.resolve_type(scalar_id);
        if columns == 1 {
            return resolved;
        }
        let b = &self.builtins;
        if resolved == b.float_ty {
            match columns {
                2 => b.float2_ty,
                3 => b.float3_ty,
                4 => b.float4_ty,
                _ => resolved,
            }
        } else if resolved == b.half_ty {
            match columns {
                2 => b.half2_ty,
                3 => b.half3_ty,
                4 => b.half4_ty,
                _ => resolved,
            }
        } else if resolved == b.int_ty {
            match columns {
                2 => b.int2_ty,
                3 => b.int3_ty,
                4 => b.int4_ty,
                _ => resolved,
            }
        } else if resolved == b.short_ty {
            match columns {
                2 => b.short2_ty,
                3 => b.short3_ty,
                4 => b.short4_ty,
                _ => resolved,
            }
        } else if resolved == b.uint_ty {
            match columns {
                2 => b.uint2_ty,
                3 => b.uint3_ty,
                4 => b.uint4_ty,
                _ => resolved,
            }
        } else if resolved == b.ushort_ty {
            match columns {
                2 => b.ushort2_ty,
                3 => b.ushort3_ty,
                4 => b.ushort4_ty,
                _ => resolved,
            }
        } else if resolved == b.bool_ty {
            match columns {
                2 => b.bool2_ty,
                3 => b.bool3_ty,
                4 => b.bool4_ty,
                _ => resolved,
            }
        } else {
            // Fallback based on NumberKind & precision
            let t = self.ty(resolved);
            match (t.number_kind, t.high_precision()) {
                (NumberKind::Float, true) => self.to_compound(b.float_ty, columns),
                (NumberKind::Float, false) => self.to_compound(b.half_ty, columns),
                (NumberKind::Signed, true) => self.to_compound(b.int_ty, columns),
                (NumberKind::Signed, false) => self.to_compound(b.short_ty, columns),
                (NumberKind::Unsigned, true) => self.to_compound(b.uint_ty, columns),
                (NumberKind::Unsigned, false) => self.to_compound(b.ushort_ty, columns),
                (NumberKind::Boolean, _) => self.to_compound(b.bool_ty, columns),
                _ => resolved,
            }
        }
    }

    #[inline]
    pub fn column_type(&self, matrix_id: TypeId) -> TypeId {
        let t = self.ty(matrix_id);
        let comp = self.component_type_id(matrix_id);
        self.to_compound(comp, t.rows)
    }

    #[inline]
    pub fn index_type(&self, type_id: TypeId) -> TypeId {
        let t = self.ty(type_id);
        if t.is_matrix() {
            self.column_type(type_id)
        } else {
            self.component_type_id(type_id)
        }
    }
}

/// Exact port of `SkSL::MemoryLayout` (OpenGL std140 / std430).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLayout {
    pub std: MemoryLayoutStandard,
}

impl MemoryLayout {
    pub const STD140: Self = Self {
        std: MemoryLayoutStandard::Std140,
    };
    pub const STD430: Self = Self {
        std: MemoryLayoutStandard::Std430,
    };

    #[inline]
    pub const fn round_up_16(n: usize) -> usize {
        (n + 15) & !15
    }

    #[inline]
    pub const fn round_up_if_needed(self, raw: usize, kind: TypeKind) -> usize {
        match self.std {
            MemoryLayoutStandard::Std140 => Self::round_up_16(raw),
            MemoryLayoutStandard::WgslUniformBase
            | MemoryLayoutStandard::WgslUniformEnableF16 => {
                if !matches!(kind, TypeKind::Matrix) {
                    Self::round_up_16(raw)
                } else {
                    raw
                }
            }
            _ => raw,
        }
    }

    #[inline]
    const fn vector_alignment(component_size: usize, columns: i32) -> usize {
        let c = columns as usize;
        component_size * (c + (c % 2))
    }

    #[inline]
    const fn is_wgsl(self) -> bool {
        matches!(
            self.std,
            MemoryLayoutStandard::WgslUniformBase
                | MemoryLayoutStandard::WgslStorageBase
                | MemoryLayoutStandard::WgslUniformEnableF16
                | MemoryLayoutStandard::WgslStorageEnableF16
        )
    }

    #[inline]
    const fn is_wgsl_f16(self) -> bool {
        matches!(
            self.std,
            MemoryLayoutStandard::WgslUniformEnableF16 | MemoryLayoutStandard::WgslStorageEnableF16
        )
    }

    #[inline]
    const fn is_metal(self) -> bool {
        matches!(self.std, MemoryLayoutStandard::Metal)
    }

    pub fn alignment(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let t = prog.ty(type_id);
        match t.type_kind {
            TypeKind::Scalar | TypeKind::Literal | TypeKind::Atomic => self.size(prog, type_id),
            TypeKind::Vector => {
                let comp = prog.component_type_id(type_id);
                Self::vector_alignment(self.size(prog, comp), t.columns)
            }
            TypeKind::Matrix => {
                let comp = prog.component_type_id(type_id);
                self.round_up_if_needed(
                    Self::vector_alignment(self.size(prog, comp), t.rows),
                    TypeKind::Matrix,
                )
            }
            TypeKind::Array => {
                let comp = prog.component_type_id(type_id);
                self.round_up_if_needed(self.alignment(prog, comp), TypeKind::Array)
            }
            TypeKind::Struct => {
                let mut result = 0usize;
                for f in &t.fields {
                    let a = self.alignment(prog, f.type_id);
                    if a > result {
                        result = a;
                    }
                }
                self.round_up_if_needed(result, TypeKind::Struct)
            }
            _ => 0,
        }
    }

    pub fn stride(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let t = prog.ty(type_id);
        match t.type_kind {
            TypeKind::Matrix => self.alignment(prog, type_id),
            TypeKind::Array => {
                let comp = prog.component_type_id(type_id);
                let mut stride = self.size(prog, comp);
                if stride > 0 {
                    let align = self.alignment(prog, comp);
                    stride += align - 1;
                    stride -= stride % align;
                    stride = self.round_up_if_needed(stride, TypeKind::Array);
                }
                stride
            }
            _ => 0,
        }
    }

    pub fn size(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let t = prog.ty(type_id);
        match t.type_kind {
            TypeKind::Scalar | TypeKind::Literal => {
                if t.is_boolean() {
                    return if self.is_wgsl() { 0 } else { 1 };
                }
                if self.is_metal() && !t.high_precision() && t.is_number() {
                    return 2;
                }
                if self.is_wgsl_f16() && !t.high_precision() && t.is_float() {
                    return 2;
                }
                4
            }
            TypeKind::Atomic => 4,
            TypeKind::Vector => {
                let comp = prog.component_type_id(type_id);
                if self.is_metal() && t.columns == 3 {
                    return 4 * self.size(prog, comp);
                }
                (t.columns as usize) * self.size(prog, comp)
            }
            TypeKind::Matrix | TypeKind::Array => {
                if t.is_unsized_array() {
                    0
                } else {
                    (t.columns as usize) * self.stride(prog, type_id)
                }
            }
            TypeKind::Struct => {
                let mut total = 0usize;
                for f in &t.fields {
                    let align = self.alignment(prog, f.type_id);
                    if align > 0 && total % align != 0 {
                        total += align - total % align;
                    }
                    total += self.size(prog, f.type_id);
                }
                let align = self.alignment(prog, type_id);
                if align == 0 {
                    0
                } else {
                    (total + align - 1) & !(align - 1)
                }
            }
            _ => 0,
        }
    }

    pub fn is_supported(self, prog: &ProgramIr, type_id: TypeId) -> bool {
        let t = prog.ty(type_id);
        match t.type_kind {
            TypeKind::Atomic => true,
            TypeKind::Scalar | TypeKind::Literal => {
                if self.is_wgsl() {
                    !t.is_boolean()
                } else {
                    true
                }
            }
            TypeKind::Vector | TypeKind::Matrix | TypeKind::Array => {
                self.is_supported(prog, prog.component_type_id(type_id))
            }
            TypeKind::Struct => t
                .fields
                .iter()
                .all(|f| self.is_supported(prog, f.type_id)),
            _ => false,
        }
    }
}

/// Exact replica of `skia_private::THashSet<SpvCapability>` (32-bit key with `SkGoodHash` =
/// `SkChecksum::Mix`), guaranteeing identical slot iteration order when emitting `OpCapability`.
#[derive(Debug, Clone, Default)]
pub struct SkiaTHashSetU32 {
    count: usize,
    slots: Vec<(u32, u32)>, // (hash, val); hash == 0 means empty
}

impl SkiaTHashSetU32 {
    #[inline]
    fn mix(mut h: u32) -> u32 {
        h ^= h >> 16;
        h = h.wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae35);
        h ^= h >> 16;
        h
    }

    #[inline]
    fn hash(key: u32) -> u32 {
        let h = Self::mix(key);
        if h != 0 { h } else { 1 }
    }

    pub fn add(&mut self, val: u32) {
        if 4 * self.count >= 3 * self.slots.len() {
            let new_cap = if self.slots.is_empty() {
                4
            } else {
                self.slots.len() * 2
            };
            self.resize(new_cap);
        }
        self.unchecked_set(val);
    }

    fn resize(&mut self, new_cap: usize) {
        let old = std::mem::replace(&mut self.slots, vec![(0, 0); new_cap]);
        self.count = 0;
        for (h, v) in old {
            if h != 0 {
                self.unchecked_set(v);
            }
        }
    }

    fn unchecked_set(&mut self, val: u32) {
        let cap = self.slots.len();
        let h = Self::hash(val);
        let mut idx = (h as usize) & (cap - 1);
        for _ in 0..cap {
            let slot = &mut self.slots[idx];
            if slot.0 == 0 {
                *slot = (h, val);
                self.count += 1;
                return;
            }
            if slot.0 == h && slot.1 == val {
                *slot = (h, val);
                return;
            }
            idx = if idx == 0 { cap - 1 } else { idx - 1 };
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots
            .iter()
            .filter_map(|&(h, v)| if h != 0 { Some(v) } else { None })
    }
}
