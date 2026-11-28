//! Shared enums, bitflags, capability mirrors, formatting helpers, and safe IR types
//! for SkSL GLSL and PipelineStage code generators.

use std::collections::HashMap;

// ============================================================================
// Constants (matching SkSLCompiler.h, SkSLProgram.h, SkSLType.h, SkSLCodeGenerator.h)
// ============================================================================

pub const SKSL_RTFLIP_NAME: &str = "u_skRTFlip";
/// `String::printf(", %g", -.475f)` produces `", -0.475"`.
pub const K_SHARPEN_TEXTURES_BIAS_ARG: &str = ", -0.475";
pub const TYPE_UNSIZED_ARRAY: i32 = -1;

pub const BUILTIN_NONE: i32 = -1;
pub const SK_POSITION_BUILTIN: i32 = 0;
pub const SK_POINTSIZE_BUILTIN: i32 = 1;
pub const SK_FRAGCOORD_BUILTIN: i32 = 15;
pub const SK_CLOCKWISE_BUILTIN: i32 = 17;
pub const SK_SAMPLEMASKIN_BUILTIN: i32 = 20;
pub const SK_VERTEXID_BUILTIN: i32 = 42;
pub const SK_INSTANCEID_BUILTIN: i32 = 43;
pub const SK_FRAGCOLOR_BUILTIN: i32 = 10001;
pub const SK_LASTFRAGCOLOR_BUILTIN: i32 = 10008;
pub const SK_SECONDARYFRAGCOLOR_BUILTIN: i32 = 10012;
pub const SK_SAMPLEMASK_BUILTIN: i32 = 10020;

// ============================================================================
// Shared Enums (discriminants verified by C++ static_asserts)
// ============================================================================

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GLSLGeneration {
    K110 = 0,
    K130 = 1,
    K140 = 2,
    K150 = 3,
    K330 = 4,
    K400 = 5,
    K420 = 6,
    K310es = 7,
    K320es = 8,
}

impl GLSLGeneration {
    pub const K100ES: Self = Self::K110;
    pub const K300ES: Self = Self::K330;

    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::K110,
            1 => Self::K130,
            2 => Self::K140,
            3 => Self::K150,
            4 => Self::K330,
            5 => Self::K400,
            6 => Self::K420,
            7 => Self::K310es,
            8 => Self::K320es,
            _ => Self::K330,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrettyPrint {
    No = 0,
    Yes = 1,
}

impl PrettyPrint {
    pub fn from_u8(v: u8) -> Self {
        if v != 0 {
            Self::Yes
        } else {
            Self::No
        }
    }
}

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
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Fragment,
            1 => Self::Vertex,
            2 => Self::Compute,
            3 => Self::GraphiteFragment,
            4 => Self::GraphiteVertex,
            5 => Self::RuntimeColorFilter,
            6 => Self::RuntimeShader,
            7 => Self::RuntimeBlender,
            8 => Self::PrivateRuntimeColorFilter,
            9 => Self::PrivateRuntimeShader,
            10 => Self::PrivateRuntimeBlender,
            11 => Self::MeshVertex,
            12 => Self::MeshFragment,
            _ => Self::Fragment,
        }
    }

    pub fn is_fragment(self) -> bool {
        matches!(self, Self::Fragment | Self::GraphiteFragment)
    }

    pub fn is_vertex(self) -> bool {
        matches!(self, Self::Vertex | Self::GraphiteVertex)
    }

    pub fn is_mesh(self) -> bool {
        matches!(self, Self::MeshVertex | Self::MeshFragment)
    }
}

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleType {
    Program = 0,
    Unknown = 1,
    SkslShared = 2,
    SkslCompute = 3,
    SkslFrag = 4,
    SkslGpu = 5,
    SkslPublic = 6,
    SkslRtShader = 7,
    SkslVert = 8,
    SkslGraphiteFrag = 9,
    SkslGraphiteVert = 10,
}

impl ModuleType {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Program,
            1 => Self::Unknown,
            2 => Self::SkslShared,
            3 => Self::SkslCompute,
            4 => Self::SkslFrag,
            5 => Self::SkslGpu,
            6 => Self::SkslPublic,
            7 => Self::SkslRtShader,
            8 => Self::SkslVert,
            9 => Self::SkslGraphiteFrag,
            10 => Self::SkslGraphiteVert,
            _ => Self::Unknown,
        }
    }
}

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
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Plus,
            1 => Self::Minus,
            2 => Self::Star,
            3 => Self::Slash,
            4 => Self::Percent,
            5 => Self::Shl,
            6 => Self::Shr,
            7 => Self::LogicalNot,
            8 => Self::LogicalAnd,
            9 => Self::LogicalOr,
            10 => Self::LogicalXor,
            11 => Self::BitwiseNot,
            12 => Self::BitwiseAnd,
            13 => Self::BitwiseOr,
            14 => Self::BitwiseXor,
            15 => Self::Eq,
            16 => Self::EqEq,
            17 => Self::Neq,
            18 => Self::Lt,
            19 => Self::Gt,
            20 => Self::LtEq,
            21 => Self::GtEq,
            22 => Self::PlusEq,
            23 => Self::MinusEq,
            24 => Self::StarEq,
            25 => Self::SlashEq,
            26 => Self::PercentEq,
            27 => Self::ShlEq,
            28 => Self::ShrEq,
            29 => Self::BitwiseAndEq,
            30 => Self::BitwiseOrEq,
            31 => Self::BitwiseXorEq,
            32 => Self::PlusPlus,
            33 => Self::MinusMinus,
            34 => Self::Comma,
            _ => Self::Comma,
        }
    }

    pub fn is_equality(self) -> bool {
        matches!(self, Self::EqEq | Self::Neq)
    }

    pub fn is_assignment(self) -> bool {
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
                | Self::BitwiseOrEq
                | Self::BitwiseXorEq
                | Self::BitwiseAndEq
        )
    }

    pub fn binary_precedence(self) -> OperatorPrecedence {
        match self {
            Self::Star | Self::Slash | Self::Percent => OperatorPrecedence::Multiplicative,
            Self::Plus | Self::Minus => OperatorPrecedence::Additive,
            Self::Shl | Self::Shr => OperatorPrecedence::Shift,
            Self::Lt | Self::Gt | Self::LtEq | Self::GtEq => OperatorPrecedence::Relational,
            Self::EqEq | Self::Neq => OperatorPrecedence::Equality,
            Self::BitwiseAnd => OperatorPrecedence::BitwiseAnd,
            Self::BitwiseXor => OperatorPrecedence::BitwiseXor,
            Self::BitwiseOr => OperatorPrecedence::BitwiseOr,
            Self::LogicalAnd => OperatorPrecedence::LogicalAnd,
            Self::LogicalXor => OperatorPrecedence::LogicalXor,
            Self::LogicalOr => OperatorPrecedence::LogicalOr,
            Self::Eq
            | Self::PlusEq
            | Self::MinusEq
            | Self::StarEq
            | Self::SlashEq
            | Self::PercentEq
            | Self::ShlEq
            | Self::ShrEq
            | Self::BitwiseAndEq
            | Self::BitwiseXorEq
            | Self::BitwiseOrEq => OperatorPrecedence::Assignment,
            Self::Comma => OperatorPrecedence::Sequence,
            _ => OperatorPrecedence::Sequence,
        }
    }

    pub fn operator_name(self) -> &'static str {
        match self {
            Self::Plus => " + ",
            Self::Minus => " - ",
            Self::Star => " * ",
            Self::Slash => " / ",
            Self::Percent => " % ",
            Self::Shl => " << ",
            Self::Shr => " >> ",
            Self::LogicalNot => "!",
            Self::LogicalAnd => " && ",
            Self::LogicalOr => " || ",
            Self::LogicalXor => " ^^ ",
            Self::BitwiseNot => "~",
            Self::BitwiseAnd => " & ",
            Self::BitwiseOr => " | ",
            Self::BitwiseXor => " ^ ",
            Self::Eq => " = ",
            Self::EqEq => " == ",
            Self::Neq => " != ",
            Self::Lt => " < ",
            Self::Gt => " > ",
            Self::LtEq => " <= ",
            Self::GtEq => " >= ",
            Self::PlusEq => " += ",
            Self::MinusEq => " -= ",
            Self::StarEq => " *= ",
            Self::SlashEq => " /= ",
            Self::PercentEq => " %= ",
            Self::ShlEq => " <<= ",
            Self::ShrEq => " >>= ",
            Self::BitwiseAndEq => " &= ",
            Self::BitwiseOrEq => " |= ",
            Self::BitwiseXorEq => " ^= ",
            Self::PlusPlus => "++",
            Self::MinusMinus => "--",
            Self::Comma => ", ",
        }
    }

    pub fn tight_operator_name(self) -> &'static str {
        let mut s = self.operator_name();
        if let Some(rest) = s.strip_prefix(' ') {
            s = rest;
        }
        if let Some(rest) = s.strip_suffix(' ') {
            s = rest;
        }
        s
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OperatorPrecedence {
    Parentheses = 1,
    Postfix = 2,
    Prefix = 3,
    Multiplicative = 4,
    Additive = 5,
    Shift = 6,
    Relational = 7,
    Equality = 8,
    BitwiseAnd = 9,
    BitwiseXor = 10,
    BitwiseOr = 11,
    LogicalAnd = 12,
    LogicalXor = 13,
    LogicalOr = 14,
    Ternary = 15,
    Assignment = 16,
    Sequence = 17,
    Statement = 18,
}

impl OperatorPrecedence {
    pub const EXPRESSION: Self = Self::Sequence;
}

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
            -1 => Self::NotIntrinsic,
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

    pub fn is_intrinsic(self) -> bool {
        self != Self::NotIntrinsic
    }
}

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

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpvDim {
    Dim1D = 0,
    Dim2D = 1,
    Dim3D = 2,
    DimCube = 3,
    DimRect = 4,
    DimBuffer = 5,
    DimSubpassData = 6,
    DimTileImageDataEXT = 4173,
    DimMax = 0x7fffffff,
}

impl SpvDim {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Dim1D,
            1 => Self::Dim2D,
            2 => Self::Dim3D,
            3 => Self::DimCube,
            4 => Self::DimRect,
            5 => Self::DimBuffer,
            6 => Self::DimSubpassData,
            4173 => Self::DimTileImageDataEXT,
            _ => Self::DimMax,
        }
    }
}

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldAccessOwnerKind {
    Default = 0,
    AnonymousInterfaceBlock = 1,
}

impl FieldAccessOwnerKind {
    pub fn from_i8(v: i8) -> Self {
        match v {
            1 => Self::AnonymousInterfaceBlock,
            _ => Self::Default,
        }
    }
}

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwizzleComponent {
    X = 0,
    Y = 1,
    Z = 2,
    W = 3,
    R = 4,
    G = 5,
    B = 6,
    A = 7,
    S = 8,
    T = 9,
    P = 10,
    Q = 11,
    UL = 12,
    UT = 13,
    UR = 14,
    UB = 15,
    Zero = 16,
    One = 17,
}

impl SwizzleComponent {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::X,
            1 => Self::Y,
            2 => Self::Z,
            3 => Self::W,
            4 => Self::R,
            5 => Self::G,
            6 => Self::B,
            7 => Self::A,
            8 => Self::S,
            9 => Self::T,
            10 => Self::P,
            11 => Self::Q,
            12 => Self::UL,
            13 => Self::UT,
            14 => Self::UR,
            15 => Self::UB,
            16 => Self::Zero,
            _ => Self::One,
        }
    }

    pub fn mask_char(self) -> char {
        match self {
            Self::X => 'x',
            Self::Y => 'y',
            Self::Z => 'z',
            Self::W => 'w',
            Self::R => 'r',
            Self::G => 'g',
            Self::B => 'b',
            Self::A => 'a',
            Self::S => 's',
            Self::T => 't',
            Self::P => 'p',
            Self::Q => 'q',
            Self::UL => 'L',
            Self::UT => 'T',
            Self::UR => 'R',
            Self::UB => 'B',
            Self::Zero => '0',
            Self::One => '1',
        }
    }
}

pub fn swizzle_mask_string(components: &[SwizzleComponent]) -> String {
    let mut s = String::with_capacity(components.len());
    for &c in components {
        s.push(c.mask_char());
    }
    s
}

/// Identifies specific builtin scalar/sampler types for exact `Type::matches(*fContext.fTypes.*)`
/// checks in GLSL codegen.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinTypeTag {
    None = 0,
    Float = 1,
    Half = 2,
    Int = 3,
    Short = 4,
    UInt = 5,
    UShort = 6,
    Bool = 7,
    FloatLiteral = 8,
    IntLiteral = 9,
    SamplerExternalOES = 10,
    Sampler2DRect = 11,
}

impl BuiltinTypeTag {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Float,
            2 => Self::Half,
            3 => Self::Int,
            4 => Self::Short,
            5 => Self::UInt,
            6 => Self::UShort,
            7 => Self::Bool,
            8 => Self::FloatLiteral,
            9 => Self::IntLiteral,
            10 => Self::SamplerExternalOES,
            11 => Self::Sampler2DRect,
            _ => Self::None,
        }
    }
}

// ============================================================================
// Bitflags (matching SkSL::ModifierFlag, SkSL::LayoutFlag, ProgramInterface::RTFlip)
// ============================================================================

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
    pub const RGBA8: i32 = 1 << 17;
    pub const RGBA32F: i32 = 1 << 18;
    pub const R32F: i32 = 1 << 19;
    pub const LOCAL_SIZE_X: i32 = 1 << 20;
    pub const LOCAL_SIZE_Y: i32 = 1 << 21;
    pub const LOCAL_SIZE_Z: i32 = 1 << 22;
}

pub mod rt_flip {
    pub const NONE: u8 = 0;
    pub const FRAG_COORD: u8 = 1 << 0;
    pub const CLOCKWISE: u8 = 1 << 1;
    pub const DERIVATIVE: u8 = 1 << 2;
}

// ============================================================================
// #[repr(C)] FFI-shared POD structs
// ============================================================================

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

impl Layout {
    /// Exact port of `SkSL::Layout::paddedDescription()`.
    pub fn padded_description(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if (self.flags & layout_flag::VULKAN) != 0 {
            parts.push("vulkan".to_string());
        }
        if (self.flags & layout_flag::METAL) != 0 {
            parts.push("metal".to_string());
        }
        if (self.flags & layout_flag::WEBGPU) != 0 {
            parts.push("webgpu".to_string());
        }
        if (self.flags & layout_flag::DIRECT3D) != 0 {
            parts.push("direct3d".to_string());
        }
        if (self.flags & layout_flag::RGBA8) != 0 {
            parts.push("rgba8".to_string());
        }
        if (self.flags & layout_flag::RGBA32F) != 0 {
            parts.push("rgba32f".to_string());
        }
        if (self.flags & layout_flag::R32F) != 0 {
            parts.push("r32f".to_string());
        }
        if self.location >= 0 {
            parts.push(format!("location = {}", self.location));
        }
        if self.offset >= 0 {
            parts.push(format!("offset = {}", self.offset));
        }
        if self.binding >= 0 {
            parts.push(format!("binding = {}", self.binding));
        }
        if self.texture >= 0 {
            parts.push(format!("texture = {}", self.texture));
        }
        if self.sampler >= 0 {
            parts.push(format!("sampler = {}", self.sampler));
        }
        if self.index >= 0 {
            parts.push(format!("index = {}", self.index));
        }
        if self.set >= 0 {
            parts.push(format!("set = {}", self.set));
        }
        if self.builtin >= 0 {
            parts.push(format!("builtin = {}", self.builtin));
        }
        if self.input_attachment_index >= 0 {
            parts.push(format!(
                "input_attachment_index = {}",
                self.input_attachment_index
            ));
        }
        if (self.flags & layout_flag::ORIGIN_UPPER_LEFT) != 0 {
            parts.push("origin_upper_left".to_string());
        }
        if (self.flags & layout_flag::BLEND_SUPPORT_ALL_EQUATIONS) != 0 {
            parts.push("blend_support_all_equations".to_string());
        }
        if (self.flags & layout_flag::PUSH_CONSTANT) != 0 {
            parts.push("push_constant".to_string());
        }
        if (self.flags & layout_flag::COLOR) != 0 {
            parts.push("color".to_string());
        }
        if self.local_size_x >= 0 {
            parts.push(format!("local_size_x = {}", self.local_size_x));
        }
        if self.local_size_y >= 0 {
            parts.push(format!("local_size_y = {}", self.local_size_y));
        }
        if self.local_size_z >= 0 {
            parts.push(format!("local_size_z = {}", self.local_size_z));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("layout ({}) ", parts.join(", "))
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub start_offset: i32,
    pub end_offset: i32,
}

impl Position {
    pub const INVALID: Self = Self {
        start_offset: -1,
        end_offset: 0,
    };
}

/// Safe mirror of `SkSL::ShaderCaps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderCaps {
    pub glsl_generation: GLSLGeneration,
    pub uses_precision_modifiers: bool,
    pub dual_source_blending_support: bool,
    pub shader_derivative_support: bool,
    pub external_texture_support: bool,
    pub builtin_fma_support: bool,
    pub builtin_determinant_support: bool,
    pub can_use_void_in_sequence_expressions: bool,
    pub can_use_min_and_abs_together: bool,
    pub can_use_fract_for_negative_values: bool,
    pub must_force_negated_atan_param_to_float: bool,
    pub must_force_negated_ldexp_param_to_multiply: bool,
    pub can_use_frag_coord: bool,
    pub rewrite_switch_statements: bool,
    pub no_default_precision_for_external_samplers: bool,
    pub rewrite_matrix_comparisons: bool,
    pub remove_const_from_function_parameters: bool,
    // Caps queried by SkSL::Setting::toLiteral
    pub float_is_32_bits: bool,
    pub integer_support: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub perlin_noise_rounding_fix: bool,
    // String caps (`None` == C++ nullptr, `Some("")` == C++ empty string)
    pub version_decl_string: Option<String>,
    pub shader_derivative_extension_string: Option<String>,
    pub external_texture_extension_string: Option<String>,
    pub second_external_texture_extension_string: Option<String>,
    pub fb_fetch_color_name: Option<String>,
}

impl Default for ShaderCaps {
    fn default() -> Self {
        Self {
            glsl_generation: GLSLGeneration::K330,
            uses_precision_modifiers: false,
            dual_source_blending_support: false,
            shader_derivative_support: false,
            external_texture_support: false,
            builtin_fma_support: true,
            builtin_determinant_support: true,
            can_use_void_in_sequence_expressions: true,
            can_use_min_and_abs_together: true,
            can_use_fract_for_negative_values: true,
            must_force_negated_atan_param_to_float: false,
            must_force_negated_ldexp_param_to_multiply: false,
            can_use_frag_coord: true,
            rewrite_switch_statements: false,
            no_default_precision_for_external_samplers: false,
            rewrite_matrix_comparisons: false,
            remove_const_from_function_parameters: false,
            float_is_32_bits: true,
            integer_support: false,
            atan2_implemented_as_atan_y_over_x: false,
            must_do_op_between_floor_and_abs: false,
            must_guard_division_even_after_explicit_zero_check: false,
            rewrite_matrix_vector_multiply: false,
            perlin_noise_rounding_fix: false,
            version_decl_string: Some(String::new()),
            shader_derivative_extension_string: None,
            external_texture_extension_string: None,
            second_external_texture_extension_string: None,
            fb_fetch_color_name: None,
        }
    }
}

impl ShaderCaps {
    pub fn must_declare_fragment_shader_output(&self) -> bool {
        self.glsl_generation > GLSLGeneration::K110
    }

    pub fn lookup_setting(&self, name: &str) -> bool {
        match name {
            "mustDoOpBetweenFloorAndAbs" => self.must_do_op_between_floor_and_abs,
            "mustGuardDivisionEvenAfterExplicitZeroCheck" => {
                self.must_guard_division_even_after_explicit_zero_check
            }
            "atan2ImplementedAsAtanYOverX" => self.atan2_implemented_as_atan_y_over_x,
            "floatIs32Bits" => self.float_is_32_bits,
            "integerSupport" => self.integer_support,
            "builtinDeterminantSupport" => self.builtin_determinant_support,
            "rewriteMatrixVectorMultiply" => self.rewrite_matrix_vector_multiply,
            "PerlinNoiseRoundingFix" => self.perlin_noise_rounding_fix,
            _ => false,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlslSettings {
    pub kind: ProgramKind,
    pub frag_color_is_in_out: bool,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub force_no_rt_flip: bool,
    pub optimize: bool,
    pub rt_flip_uniform: u8,
    pub pretty_print: PrettyPrint,
}

impl Default for GlslSettings {
    fn default() -> Self {
        Self {
            kind: ProgramKind::Fragment,
            frag_color_is_in_out: false,
            force_high_precision: false,
            sharpen_textures: false,
            force_no_rt_flip: false,
            optimize: true,
            rt_flip_uniform: rt_flip::NONE,
            pretty_print: PrettyPrint::No,
        }
    }
}

// ============================================================================
// Float formatting (exact byte-for-byte port of `skstd::to_string(float)`)
// ============================================================================

fn format_general_f64(value: f64, precision: usize) -> String {
    debug_assert!(precision >= 1);

    if value.is_nan() {
        return if value.is_sign_negative() {
            String::from("-nan")
        } else {
            String::from("nan")
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            String::from("-inf")
        } else {
            String::from("inf")
        };
    }

    let neg = value.is_sign_negative();
    let abs = value.abs();

    if abs == 0.0 {
        return if neg {
            String::from("-0")
        } else {
            String::from("0")
        };
    }

    let sci = format!("{:.prec$e}", abs, prec = precision - 1);
    let e_pos = sci.find('e').expect("scientific format contains 'e'");
    let mantissa = &sci[..e_pos];
    let exp: i32 = sci[e_pos + 1..]
        .parse()
        .expect("scientific format exponent is valid i32");

    let mut digits = Vec::with_capacity(precision);
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            digits.push(b);
        }
    }

    let mut out = String::with_capacity(precision + 10);
    if neg {
        out.push('-');
    }

    if exp < -4 || exp >= precision as i32 {
        let mut last_nonzero = digits.len();
        while last_nonzero > 1 && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        out.push(digits[0] as char);
        if last_nonzero > 1 {
            out.push('.');
            for &d in &digits[1..last_nonzero] {
                out.push(d as char);
            }
        }
        out.push('e');
        if exp < 0 {
            out.push('-');
        } else {
            out.push('+');
        }
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out.push('0');
        }
        out.push_str(&abs_exp.to_string());
    } else if exp < 0 {
        let mut last_nonzero = digits.len();
        while last_nonzero > 0 && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        out.push_str("0.");
        for _ in 0..((-exp - 1) as usize) {
            out.push('0');
        }
        for &d in &digits[..last_nonzero] {
            out.push(d as char);
        }
    } else {
        let int_digits = (exp + 1) as usize;
        for &d in &digits[..int_digits] {
            out.push(d as char);
        }
        let mut last_nonzero = digits.len();
        while last_nonzero > int_digits && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        if last_nonzero > int_digits {
            out.push('.');
            for &d in &digits[int_digits..last_nonzero] {
                out.push(d as char);
            }
        }
    }

    out
}

/// Exact port of `skstd::to_string(float)` in `src/sksl/SkSLString.cpp`.
pub fn to_string_f32(value: f32) -> String {
    let mut text = format_general_f64(value as f64, 7);
    if value.is_finite() {
        let roundtripped = text.parse::<f64>().unwrap_or(f64::NAN) as f32;
        if value != roundtripped {
            text = format_general_f64(value as f64, 9);
        }
    }
    if !text.contains('.') && !text.contains('e') {
        text.push_str(".0");
    }
    text
}

// ============================================================================
// Safe Rust IR Arena (shared by GLSL and PipelineStage code generators)
// ============================================================================

pub type TypeId = u32;
pub type VarId = u32;
pub type FuncDeclId = u32;
pub type ExprId = u32;
pub type StmtId = u32;
pub type ElementId = u32;

pub const INVALID_ID: u32 = u32::MAX;

#[derive(Debug, Clone)]
pub struct FieldIr {
    pub layout: Layout,
    pub modifier_flags: i32,
    pub name: String,
    pub type_id: TypeId,
}

#[derive(Debug, Clone)]
pub struct TypeIr {
    pub name: String,
    pub display_name: String,
    pub type_kind: TypeKind,
    pub number_kind: NumberKind,
    /// Result of `raw.resolve().scalarTypeForLiteral()`.
    pub resolved_type: TypeId,
    /// Result of `type.componentType()` (or `INVALID_ID` if none).
    pub component_type: TypeId,
    pub columns: i32,
    pub rows: i32,
    pub dimensions: SpvDim,
    pub builtin_tag: BuiltinTypeTag,
    pub is_effect_child: bool,
    pub is_opaque: bool,
    pub fields: Vec<FieldIr>,
}

impl TypeIr {
    pub fn is_array(&self) -> bool {
        self.type_kind == TypeKind::Array
    }

    pub fn is_unsized_array(&self) -> bool {
        self.type_kind == TypeKind::Array && self.columns == TYPE_UNSIZED_ARRAY
    }

    pub fn is_vector(&self) -> bool {
        self.type_kind == TypeKind::Vector
    }

    pub fn is_matrix(&self) -> bool {
        self.type_kind == TypeKind::Matrix
    }

    pub fn is_void(&self) -> bool {
        self.type_kind == TypeKind::Void
    }

    pub fn is_signed(&self) -> bool {
        self.number_kind == NumberKind::Signed
    }

    pub fn is_unsigned(&self) -> bool {
        self.number_kind == NumberKind::Unsigned
    }

    pub fn is_integer(&self) -> bool {
        matches!(self.number_kind, NumberKind::Signed | NumberKind::Unsigned)
    }

    pub fn is_boolean(&self) -> bool {
        self.number_kind == NumberKind::Boolean
    }
}

#[derive(Debug, Clone)]
pub struct VarIr {
    pub name: String,
    pub mangled_name: String,
    pub type_id: TypeId,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub is_builtin: bool,
}

#[derive(Debug, Clone)]
pub struct FuncDeclIr {
    pub name: String,
    pub mangled_name: String,
    pub return_type: TypeId,
    pub modifier_flags: i32,
    pub module_type: ModuleType,
    pub intrinsic_kind: IntrinsicKind,
    pub is_main: bool,
    pub params: Vec<VarId>,
    pub main_coords_param: Option<VarId>,
    pub main_input_color_param: Option<VarId>,
    pub main_dest_color_param: Option<VarId>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiteralValue {
    Bool(bool),
    Int(i64),
    Float(f32),
}

#[derive(Debug, Clone)]
pub struct ExprNode {
    pub expr_type: TypeId,
    pub kind: ExprIr,
}

#[derive(Debug, Clone)]
pub enum ExprIr {
    Binary {
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
        right_contains_rt_adjust: bool,
    },
    ChildCall {
        child: VarId,
        args: Vec<ExprId>,
    },
    ConstructorArrayCast {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorCompound {
        type_id: TypeId,
        args: Vec<ExprId>,
        first_arg_is_trivial: bool,
    },
    ConstructorDiagonalMatrix {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorAny {
        type_id: TypeId,
        args: Vec<ExprId>,
    },
    ConstructorCast {
        type_id: TypeId,
        arg: ExprId,
    },
    Empty,
    FieldAccess {
        base: ExprId,
        field_index: usize,
        owner_kind: FieldAccessOwnerKind,
    },
    FunctionCall {
        call_site_id: u32,
        func: FuncDeclId,
        args: Vec<ExprId>,
    },
    Index {
        base: ExprId,
        index: ExprId,
    },
    Literal {
        value: LiteralValue,
    },
    Postfix {
        op: OperatorKind,
        operand: ExprId,
    },
    Prefix {
        op: OperatorKind,
        operand: ExprId,
    },
    Setting {
        name: String,
    },
    Swizzle {
        base: ExprId,
        components: Vec<SwizzleComponent>,
    },
    Ternary {
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
    },
    VariableReference {
        var: VarId,
        pos: Position,
    },
}

#[derive(Debug, Clone)]
pub struct SwitchCaseIr {
    pub is_default: bool,
    pub value: i64,
    pub stmt: StmtId,
}

#[derive(Debug, Clone)]
pub struct StmtNode {
    pub is_empty: bool,
    pub kind: StmtIr,
}

#[derive(Debug, Clone)]
pub enum StmtIr {
    Block {
        is_scope: bool,
        children: Vec<StmtId>,
    },
    Break,
    Continue,
    Discard,
    Do {
        stmt: StmtId,
        test: ExprId,
    },
    Expression {
        expr: ExprId,
        has_side_effects: bool,
    },
    For {
        init: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        body: StmtId,
    },
    If {
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
    },
    Nop,
    Return {
        expr: Option<ExprId>,
    },
    Switch {
        value: ExprId,
        cases: Vec<SwitchCaseIr>,
    },
    VarDeclaration {
        var: VarId,
        base_type: TypeId,
        array_size: i32,
        value: Option<ExprId>,
        pos: Position,
        /// Opaque pointer to `const SkSL::VarDeclaration*` for PipelineStage `declareUniform`.
        opaque_decl_ptr: usize,
    },
}

#[derive(Debug, Clone)]
pub enum ProgramElementIr {
    Extension {
        name: String,
    },
    Function {
        decl: FuncDeclId,
        body_children: Vec<StmtId>,
    },
    FunctionPrototype {
        decl: FuncDeclId,
    },
    GlobalVar {
        decl: StmtId,
    },
    InterfaceBlock {
        var: VarId,
        type_name: String,
        struct_type: TypeId,
        instance_name: String,
        array_size: i32,
    },
    Modifiers {
        layout: Layout,
        modifier_flags: i32,
    },
    StructDefinition {
        type_id: TypeId,
    },
}

/// Specialization metadata for `PipelineStageCodeGenerator`.
#[derive(Debug, Clone, Default)]
pub struct SpecializationEntry {
    /// Ordered in `decl.params` order: `(param_var_id, target_global_var_id, expr_description)`.
    pub param_mappings: Vec<(VarId, VarId, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct SpecializationTable {
    /// Key present with empty Vec -> function has specialized params but 0 instantiations (discard).
    /// Key absent -> function is unspecialized (emit once with index `-1`).
    pub func_specializations: HashMap<FuncDeclId, Vec<SpecializationEntry>>,
    /// Maps `(call_site_id, parent_specialization_index)` -> `target_specialization_index`.
    pub call_map: HashMap<(u32, i32), i32>,
}

/// Complete lowered IR for a `SkSL::Program`.
#[derive(Debug, Clone, Default)]
pub struct ProgramIr {
    pub types: Vec<TypeIr>,
    pub vars: Vec<VarIr>,
    pub funcs: Vec<FuncDeclIr>,
    pub exprs: Vec<ExprNode>,
    pub stmts: Vec<StmtNode>,
    pub elements: Vec<ProgramElementIr>,
    pub shared_elements: Vec<ElementId>,
    pub owned_elements: Vec<ElementId>,
    /// PipelineStage-only: variable names where `counts.fVarExists == true` in `ProgramUsage`.
    pub usage_var_names: Vec<String>,
    /// PipelineStage-only: specialization map.
    pub specialization: SpecializationTable,
}

impl ProgramIr {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_type(&mut self, t: TypeIr) -> TypeId {
        let id = self.types.len() as TypeId;
        self.types.push(t);
        id
    }

    pub fn add_var(&mut self, v: VarIr) -> VarId {
        let id = self.vars.len() as VarId;
        self.vars.push(v);
        id
    }

    pub fn add_func(&mut self, f: FuncDeclIr) -> FuncDeclId {
        let id = self.funcs.len() as FuncDeclId;
        self.funcs.push(f);
        id
    }

    pub fn add_expr(&mut self, e: ExprNode) -> ExprId {
        let id = self.exprs.len() as ExprId;
        self.exprs.push(e);
        id
    }

    pub fn add_stmt(&mut self, s: StmtNode) -> StmtId {
        let id = self.stmts.len() as StmtId;
        self.stmts.push(s);
        id
    }

    pub fn add_element(&mut self, e: ProgramElementIr, is_shared: bool) -> ElementId {
        let id = self.elements.len() as ElementId;
        self.elements.push(e);
        if is_shared {
            self.shared_elements.push(id);
        } else {
            self.owned_elements.push(id);
        }
        id
    }

    /// Iterates `shared_elements` followed by `owned_elements`, matching `SkSL::Program::elements()`.
    pub fn all_elements(&self) -> impl Iterator<Item = ElementId> + '_ {
        self.shared_elements
            .iter()
            .copied()
            .chain(self.owned_elements.iter().copied())
    }

    pub fn ty(&self, id: TypeId) -> &TypeIr {
        &self.types[id as usize]
    }

    pub fn var(&self, id: VarId) -> &VarIr {
        &self.vars[id as usize]
    }

    pub fn func(&self, id: FuncDeclId) -> &FuncDeclIr {
        &self.funcs[id as usize]
    }

    pub fn expr(&self, id: ExprId) -> &ExprNode {
        &self.exprs[id as usize]
    }

    pub fn stmt(&self, id: StmtId) -> &StmtNode {
        &self.stmts[id as usize]
    }

    pub fn element(&self, id: ElementId) -> &ProgramElementIr {
        &self.elements[id as usize]
    }

    pub fn matches_float_scalar(&self, id: TypeId) -> bool {
        let t = self.ty(id);
        t.type_kind == TypeKind::Scalar && t.builtin_tag == BuiltinTypeTag::Float
    }

    pub fn matches_float_vec(&self, id: TypeId, cols: i32) -> bool {
        let t = self.ty(id);
        t.type_kind == TypeKind::Vector
            && t.columns == cols
            && t.component_type != INVALID_ID
            && self.ty(t.component_type).builtin_tag == BuiltinTypeTag::Float
    }

    pub fn matches_square_float_or_half_mat(&self, id: TypeId, dim: i32) -> bool {
        let t = self.ty(id);
        t.type_kind == TypeKind::Matrix
            && t.columns == dim
            && t.rows == dim
            && t.component_type != INVALID_ID
            && matches!(
                self.ty(t.component_type).builtin_tag,
                BuiltinTypeTag::Float | BuiltinTypeTag::Half
            )
    }
}
