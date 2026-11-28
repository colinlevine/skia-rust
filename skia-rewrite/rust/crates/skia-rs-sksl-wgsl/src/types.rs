//! Shared enums, bitflags, memory layout, capability mirrors, float formatting,
//! and safe IR arena types for the SkSL WebGPU Shading Language (WGSL) code generator.

// ============================================================================
// Constants (matching SkSLCompiler.h, SkSLProgram.h, SkSLType.h, SkSLCodeGenerator.h)
// ============================================================================

pub const K_SHARPEN_TEXTURES_BIAS: f32 = -0.475;
pub const TYPE_UNSIZED_ARRAY: i32 = -1;

pub const BUILTIN_NONE: i32 = -1;
pub const SK_POSITION_BUILTIN: i32 = 0;
pub const SK_POINTSIZE_BUILTIN: i32 = 1;
pub const SK_FRAGCOORD_BUILTIN: i32 = 15;
pub const SK_CLOCKWISE_BUILTIN: i32 = 17;
pub const SK_SAMPLEMASKIN_BUILTIN: i32 = 20;
pub const SK_NUMWORKGROUPS_BUILTIN: i32 = 24;
pub const SK_WORKGROUPID_BUILTIN: i32 = 26;
pub const SK_LOCALINVOCATIONID_BUILTIN: i32 = 27;
pub const SK_GLOBALINVOCATIONID_BUILTIN: i32 = 28;
pub const SK_LOCALINVOCATIONINDEX_BUILTIN: i32 = 29;
pub const SK_SUBGROUPSIZE_BUILTIN: i32 = 36;
pub const SK_SUBGROUPID_BUILTIN: i32 = 40;
pub const SK_SUBGROUPINVOCATIONID_BUILTIN: i32 = 41;
pub const SK_VERTEXID_BUILTIN: i32 = 42;
pub const SK_INSTANCEID_BUILTIN: i32 = 43;
pub const SK_FRAGCOLOR_BUILTIN: i32 = 10001;
pub const SK_LASTFRAGCOLOR_BUILTIN: i32 = 10008;
pub const SK_SECONDARYFRAGCOLOR_BUILTIN: i32 = 10012;
pub const SK_SAMPLEMASK_BUILTIN: i32 = 10020;

pub const fn is_subgroup_builtin(builtin: i32) -> bool {
    builtin == SK_SUBGROUPSIZE_BUILTIN
        || builtin == SK_SUBGROUPID_BUILTIN
        || builtin == SK_SUBGROUPINVOCATIONID_BUILTIN
}

// ============================================================================
// Shared Enums (discriminants verified by C++ static_asserts)
// ============================================================================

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

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncludeSyntheticCode {
    No = 0,
    Yes = 1,
}

impl IncludeSyntheticCode {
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

    pub fn is_compute(self) -> bool {
        self == Self::Compute
    }

    pub fn is_runtime_shader(self) -> bool {
        matches!(self, Self::RuntimeShader | Self::PrivateRuntimeShader)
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

    pub fn is_compound_assignment(self) -> bool {
        self.is_assignment() && self != Self::Eq
    }

    pub fn remove_assignment(self) -> Self {
        match self {
            Self::PlusEq => Self::Plus,
            Self::MinusEq => Self::Minus,
            Self::StarEq => Self::Star,
            Self::SlashEq => Self::Slash,
            Self::PercentEq => Self::Percent,
            Self::ShlEq => Self::Shl,
            Self::ShrEq => Self::Shr,
            Self::BitwiseOrEq => Self::BitwiseOr,
            Self::BitwiseXorEq => Self::BitwiseXor,
            Self::BitwiseAndEq => Self::BitwiseAnd,
            other => other,
        }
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
        self.operator_name().trim()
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

    pub fn is_subgroup(self) -> bool {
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

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableRefKind {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    Pointer = 3,
}

impl VariableRefKind {
    pub fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Read,
            1 => Self::Write,
            2 => Self::ReadWrite,
            3 => Self::Pointer,
            _ => Self::Read,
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
            16 => Self::Zero,
            17 => Self::One,
            _ => Self::X,
        }
    }

    pub fn mask_char(self) -> char {
        match self {
            Self::X => 'x',
            Self::Y => 'y',
            Self::Z => 'z',
            Self::W => 'w',
            Self::Zero => '0',
            Self::One => '1',
        }
    }

    pub fn mask_string(components: &[Self]) -> String {
        let mut s = String::with_capacity(components.len());
        for &c in components {
            s.push(c.mask_char());
        }
        s
    }

    pub fn is_identity(components: &[Self]) -> bool {
        for (i, &c) in components.iter().enumerate() {
            if (c as i8) as usize != i {
                return false;
            }
        }
        true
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
    DimMax = 0x7fff_ffff,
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
            _ => Self::DimMax,
        }
    }
}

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
    Half4 = 10,
    Float2 = 11,
    AtomicUInt = 12,
    WriteOnlyTexture2D = 13,
    ReadOnlyTexture2D = 14,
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
            10 => Self::Half4,
            11 => Self::Float2,
            12 => Self::AtomicUInt,
            13 => Self::WriteOnlyTexture2D,
            14 => Self::ReadOnlyTexture2D,
            _ => Self::None,
        }
    }
}

// ============================================================================
// ModifierFlag & LayoutFlag bitmasks (verified by C++ static_asserts)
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
    pub const ALL_PIXEL_FORMATS: i32 = RGBA8 | RGBA32F | R32F;
    pub const LOCAL_SIZE_X: i32 = 1 << 20;
    pub const LOCAL_SIZE_Y: i32 = 1 << 21;
    pub const LOCAL_SIZE_Z: i32 = 1 << 22;
}

// ============================================================================
// MemoryLayout (exact port of src/sksl/SkSLMemoryLayout.h)
// ============================================================================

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLayout {
    pub std: MemoryLayoutStandard,
}

impl MemoryLayout {
    pub const fn new(std: MemoryLayoutStandard) -> Self {
        Self { std }
    }

    pub const fn is_wgsl_base(self) -> bool {
        matches!(
            self.std,
            MemoryLayoutStandard::WgslUniformBase | MemoryLayoutStandard::WgslStorageBase
        )
    }

    pub const fn is_wgsl_f16(self) -> bool {
        matches!(
            self.std,
            MemoryLayoutStandard::WgslUniformEnableF16 | MemoryLayoutStandard::WgslStorageEnableF16
        )
    }

    pub const fn is_wgsl_uniform(self) -> bool {
        matches!(
            self.std,
            MemoryLayoutStandard::WgslUniformBase | MemoryLayoutStandard::WgslUniformEnableF16
        )
    }

    pub const fn is_wgsl(self) -> bool {
        self.is_wgsl_base() || self.is_wgsl_f16()
    }

    pub const fn is_metal(self) -> bool {
        matches!(self.std, MemoryLayoutStandard::Metal)
    }

    pub const fn round_up_16(n: usize) -> usize {
        (n + 15) & !15
    }

    pub fn round_up_if_needed(self, raw: usize, kind: TypeKind) -> usize {
        if self.std == MemoryLayoutStandard::Std140 {
            return Self::round_up_16(raw);
        }
        if self.is_wgsl_uniform() && kind != TypeKind::Matrix {
            return Self::round_up_16(raw);
        }
        raw
    }

    const fn vector_alignment(component_size: usize, columns: i32) -> usize {
        let cols = columns as usize;
        component_size * (cols + (cols % 2))
    }

    pub fn alignment(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let ty = prog.ty(type_id);
        match ty.type_kind {
            TypeKind::Scalar | TypeKind::Atomic => self.size(prog, type_id),
            TypeKind::Vector => {
                Self::vector_alignment(self.size(prog, ty.component_type), ty.columns)
            }
            TypeKind::Matrix => self.round_up_if_needed(
                Self::vector_alignment(self.size(prog, ty.component_type), ty.rows),
                ty.type_kind,
            ),
            TypeKind::Array => {
                self.round_up_if_needed(self.alignment(prog, ty.component_type), ty.type_kind)
            }
            TypeKind::Struct => {
                let mut result = 0usize;
                for f in &ty.fields {
                    let a = self.alignment(prog, f.type_id);
                    if a > result {
                        result = a;
                    }
                }
                self.round_up_if_needed(result, ty.type_kind)
            }
            _ => 0,
        }
    }

    pub fn stride(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let ty = prog.ty(type_id);
        match ty.type_kind {
            TypeKind::Matrix => self.alignment(prog, type_id),
            TypeKind::Array => {
                let mut stride = self.size(prog, ty.component_type);
                if stride > 0 {
                    let align = self.alignment(prog, ty.component_type);
                    stride += align - 1;
                    stride -= stride % align;
                    stride = self.round_up_if_needed(stride, ty.type_kind);
                }
                stride
            }
            _ => 0,
        }
    }

    pub fn size(self, prog: &ProgramIr, type_id: TypeId) -> usize {
        let ty = prog.ty(type_id);
        match ty.type_kind {
            TypeKind::Scalar => {
                if ty.is_boolean() {
                    return if self.is_wgsl() { 0 } else { 1 };
                }
                if self.is_metal() && !ty.high_precision && ty.is_number() {
                    return 2;
                }
                if self.is_wgsl_f16() && !ty.high_precision && ty.is_float() {
                    return 2;
                }
                4
            }
            TypeKind::Atomic => 4,
            TypeKind::Vector => {
                if self.is_metal() && ty.columns == 3 {
                    4 * self.size(prog, ty.component_type)
                } else {
                    (ty.columns as usize) * self.size(prog, ty.component_type)
                }
            }
            TypeKind::Matrix | TypeKind::Array => {
                if ty.is_unsized_array() {
                    0
                } else {
                    (ty.columns as usize) * self.stride(prog, type_id)
                }
            }
            TypeKind::Struct => {
                let mut total = 0usize;
                for f in &ty.fields {
                    let align = self.alignment(prog, f.type_id);
                    if align > 0 && total % align != 0 {
                        total += align - (total % align);
                    }
                    total += self.size(prog, f.type_id);
                }
                let align = self.alignment(prog, type_id);
                if align == 0 {
                    total
                } else {
                    (total + align - 1) & !(align - 1)
                }
            }
            _ => 0,
        }
    }

    pub fn is_supported(self, prog: &ProgramIr, type_id: TypeId) -> bool {
        let ty = prog.ty(type_id);
        match ty.type_kind {
            TypeKind::Atomic => true,
            TypeKind::Scalar => {
                if self.is_wgsl() {
                    !ty.is_boolean()
                } else {
                    true
                }
            }
            TypeKind::Vector | TypeKind::Matrix | TypeKind::Array => {
                self.is_supported(prog, ty.component_type)
            }
            TypeKind::Struct => ty
                .fields
                .iter()
                .all(|f| self.is_supported(prog, f.type_id)),
            _ => false,
        }
    }
}

// ============================================================================
// Position, Layout, Diagnostics, Settings & ShaderCaps
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub start_offset: i32,
    pub end_offset: i32,
}

impl Position {
    pub const INVALID: Self = Self {
        start_offset: -1,
        end_offset: -1,
    };

    pub const fn range(start: i32, end: i32) -> Self {
        Self {
            start_offset: start,
            end_offset: end,
        }
    }
}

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
            flags: 0,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub pos: Position,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct WgslOutput {
    pub code: String,
    pub errors: Vec<Diagnostic>,
}

impl WgslOutput {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgslShaderCaps {
    pub subgroup_support: bool,
    pub subgroup_maximal_reconvergence: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub float_is_32_bits: bool,
    pub integer_support: bool,
    pub builtin_determinant_support: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub perlin_noise_rounding_fix: bool,
}

impl Default for WgslShaderCaps {
    fn default() -> Self {
        Self {
            subgroup_support: false,
            subgroup_maximal_reconvergence: false,
            must_do_op_between_floor_and_abs: false,
            must_guard_division_even_after_explicit_zero_check: false,
            atan2_implemented_as_atan_y_over_x: false,
            float_is_32_bits: true,
            integer_support: true,
            builtin_determinant_support: true,
            rewrite_matrix_vector_multiply: false,
            perlin_noise_rounding_fix: false,
        }
    }
}

impl WgslShaderCaps {
    pub fn setting_value(&self, name: &str) -> bool {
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
pub struct WgslSettings {
    pub default_uniform_binding: i32,
    pub default_uniform_set: i32,
    pub kind: i8,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub optimize: bool,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub use_subgroups: bool,
    pub pretty_print: u8,
    pub include_synthetic_code: u8,
    pub emit_debug_comments: bool,
    pub _pad: [u8; 2],
}

impl Default for WgslSettings {
    fn default() -> Self {
        Self {
            default_uniform_binding: 0,
            default_uniform_set: 0,
            kind: ProgramKind::Fragment as i8,
            force_high_precision: false,
            sharpen_textures: false,
            optimize: true,
            use_last_frag_color: false,
            output_secondary_color: false,
            use_subgroups: false,
            pretty_print: PrettyPrint::No as u8,
            include_synthetic_code: IncludeSyntheticCode::No as u8,
            emit_debug_comments: false,
            _pad: [0; 2],
        }
    }
}

// ============================================================================
// Exact SkSL Float Formatting (matching skstd::to_string(float) & printf %g)
// ============================================================================

/// Exact C `printf("%.*g", precision, value)` formatter for finite/non-finite IEEE-754 doubles.
pub fn format_general_f64(value: f64, precision: usize) -> String {
    if value.is_nan() {
        return String::from("nan");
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
// Safe Rust IR Arena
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
    pub pos: Position,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub name: String,
    pub type_id: TypeId,
}

#[derive(Debug, Clone)]
pub struct TypeIr {
    pub name: String,
    pub display_name: String,
    pub abbreviated_name: String,
    pub pos: Position,
    pub type_kind: TypeKind,
    pub number_kind: NumberKind,
    pub texture_access: TextureAccess,
    /// Result of `raw.resolve().scalarTypeForLiteral()`.
    pub resolved_type: TypeId,
    /// Result of `type.componentType()`.
    pub component_type: TypeId,
    /// Result of `type.columnType(context)` for matrix types (`INVALID_ID` otherwise).
    pub column_type: TypeId,
    pub columns: i32,
    pub rows: i32,
    pub slot_count: usize,
    pub dimensions: SpvDim,
    pub builtin_tag: BuiltinTypeTag,
    pub high_precision: bool,
    pub is_interface_block: bool,
    pub fields: Vec<FieldIr>,
}

impl TypeIr {
    pub fn is_scalar(&self) -> bool {
        self.type_kind == TypeKind::Scalar || self.type_kind == TypeKind::Literal
    }

    pub fn is_vector(&self) -> bool {
        self.type_kind == TypeKind::Vector
    }

    pub fn is_matrix(&self) -> bool {
        self.type_kind == TypeKind::Matrix
    }

    pub fn is_array(&self) -> bool {
        self.type_kind == TypeKind::Array
    }

    pub fn is_unsized_array(&self) -> bool {
        self.type_kind == TypeKind::Array && self.columns == TYPE_UNSIZED_ARRAY
    }

    pub fn is_struct(&self) -> bool {
        self.type_kind == TypeKind::Struct
    }

    pub fn is_void(&self) -> bool {
        self.type_kind == TypeKind::Void
    }

    pub fn is_sampler(&self) -> bool {
        self.type_kind == TypeKind::Sampler
    }

    pub fn is_atomic(&self) -> bool {
        self.type_kind == TypeKind::Atomic
    }

    pub fn is_opaque(&self) -> bool {
        matches!(
            self.type_kind,
            TypeKind::Atomic
                | TypeKind::Blender
                | TypeKind::ColorFilter
                | TypeKind::Sampler
                | TypeKind::SeparateSampler
                | TypeKind::Shader
                | TypeKind::Texture
        )
    }

    pub fn is_float(&self) -> bool {
        self.number_kind == NumberKind::Float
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

    pub fn is_number(&self) -> bool {
        matches!(
            self.number_kind,
            NumberKind::Float | NumberKind::Signed | NumberKind::Unsigned
        )
    }

    pub fn is_boolean(&self) -> bool {
        self.number_kind == NumberKind::Boolean
    }
}

#[derive(Debug, Clone)]
pub struct VarIr {
    pub name: String,
    pub mangled_name: String,
    pub pos: Position,
    pub var_decl_pos: Position,
    pub type_id: TypeId,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub storage: VariableStorage,
    pub is_builtin: bool,
    /// Struct `TypeId` of the owning `InterfaceBlock` if `var.interfaceBlock() != nullptr`,
    /// else `INVALID_ID`.
    pub interface_block_type: TypeId,
    /// Initial value expression if declared with one (`var.initialValue()`).
    pub initial_value: Option<ExprId>,
    /// Write count from `ProgramUsage::get(var).fWrite` (or `-1` to compute from IR).
    pub write_count: i32,
}

#[derive(Debug, Clone)]
pub struct FuncDeclIr {
    pub name: String,
    pub mangled_name: String,
    pub return_type: TypeId,
    pub modifier_flags: i32,
    pub intrinsic_kind: IntrinsicKind,
    pub is_main: bool,
    pub params: Vec<VarId>,
    pub main_coords_param: Option<VarId>,
}

impl FuncDeclIr {
    pub fn is_intrinsic(&self) -> bool {
        self.intrinsic_kind != IntrinsicKind::NotIntrinsic
    }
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
    pub pos: Position,
    pub kind: ExprIr,
}

#[derive(Debug, Clone)]
pub enum ExprIr {
    Binary {
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
    },
    ConstructorArray {
        type_id: TypeId,
        args: Vec<ExprId>,
    },
    ConstructorStruct {
        type_id: TypeId,
        args: Vec<ExprId>,
    },
    ConstructorArrayCast {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorCompound {
        type_id: TypeId,
        args: Vec<ExprId>,
    },
    ConstructorDiagonalMatrix {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorSplat {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorMatrixResize {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorScalarCast {
        type_id: TypeId,
        arg: ExprId,
    },
    ConstructorCompoundCast {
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
        func: FuncDeclId,
        args: Vec<ExprId>,
        /// Constant integer value of `args[1]` when `func` is `subgroupBroadcast`.
        const_int_arg: Option<i64>,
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
        ref_kind: VariableRefKind,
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
    pub pos: Position,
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
    },
    For {
        init: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        body: StmtId,
        unroll_count: Option<i32>,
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
    },
}

#[derive(Debug, Clone)]
pub enum ProgramElementIr {
    Extension {
        name: String,
    },
    Function {
        pos: Position,
        decl: FuncDeclId,
        body: StmtId,
    },
    FunctionPrototype {
        decl: FuncDeclId,
    },
    GlobalVar {
        decl: StmtId,
        pos: Position,
    },
    InterfaceBlock {
        var: VarId,
        type_name: String,
        struct_type: TypeId,
        instance_name: String,
        array_size: i32,
    },
    Modifiers {
        pos: Position,
        layout: Layout,
    },
    StructDefinition {
        type_id: TypeId,
    },
}

/// Complete lowered IR for an `SkSL::Program`.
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

    /// Exact port of `Analysis::IsCompileTimeConstant(const Expression&)`.
    pub fn is_compile_time_constant(&self, expr_id: ExprId) -> bool {
        match &self.expr(expr_id).kind {
            ExprIr::Literal { .. } => true,
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorCompound { args, .. }
            | ExprIr::ConstructorStruct { args, .. } => {
                args.iter().all(|&a| self.is_compile_time_constant(a))
            }
            ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. } => self.is_compile_time_constant(*arg),
            _ => false,
        }
    }

    /// Exact port of `Analysis::IsConstantExpression(const Expression&)`.
    pub fn is_constant_expression(&self, expr_id: ExprId) -> bool {
        match &self.expr(expr_id).kind {
            ExprIr::Literal { .. } | ExprIr::Setting { .. } => true,
            ExprIr::VariableReference { var, .. } => {
                let v = self.var(*var);
                (v.modifier_flags & modifier_flag::CONST) != 0
                    && matches!(v.storage, VariableStorage::Global | VariableStorage::Local)
            }
            ExprIr::Binary { op, left, right } => {
                if *op == OperatorKind::Comma {
                    return false;
                }
                self.is_constant_expression(*left) && self.is_constant_expression(*right)
            }
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorCompound { args, .. }
            | ExprIr::ConstructorStruct { args, .. } => {
                args.iter().all(|&a| self.is_constant_expression(a))
            }
            ExprIr::ConstructorArrayCast { arg, .. }
            | ExprIr::ConstructorCompoundCast { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. } => self.is_constant_expression(*arg),
            ExprIr::FieldAccess { base, .. } | ExprIr::Swizzle { base, .. } => {
                self.is_constant_expression(*base)
            }
            ExprIr::Index { base, index } => {
                self.is_constant_expression(*base) && self.is_constant_expression(*index)
            }
            ExprIr::Prefix { operand, .. } | ExprIr::Postfix { operand, .. } => {
                self.is_constant_expression(*operand)
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.is_constant_expression(*test)
                    && self.is_constant_expression(*if_true)
                    && self.is_constant_expression(*if_false)
            }
            ExprIr::FunctionCall { .. } | ExprIr::Empty => false,
        }
    }

    /// Exact port of `ConstantFolder::GetConstantValueOrNull(const Expression&)`.
    pub fn get_constant_value_or_null(&self, mut expr_id: ExprId) -> Option<ExprId> {
        let mut depth = 0;
        while let ExprIr::VariableReference { var, ref_kind } = self.expr(expr_id).kind {
            if ref_kind != VariableRefKind::Read {
                return None;
            }
            let v = self.var(var);
            if (v.modifier_flags & modifier_flag::CONST) == 0 {
                return None;
            }
            expr_id = v.initial_value?;
            depth += 1;
            if depth > 64 {
                return None;
            }
        }
        if self.is_compile_time_constant(expr_id) {
            Some(expr_id)
        } else {
            None
        }
    }

    /// Exact port of `ConstantFolder::GetConstantInt(const Expression&, SKSL_INT*)`.
    pub fn get_constant_int(&self, expr_id: ExprId) -> Option<i64> {
        let c = self.get_constant_value_or_null(expr_id)?;
        match self.expr(c).kind {
            ExprIr::Literal {
                value: LiteralValue::Int(v),
            } => Some(v),
            _ => None,
        }
    }

    /// Exact port of `Analysis::IsTrivialExpression(const Expression&)`.
    pub fn is_trivial_expression(&self, expr_id: ExprId) -> bool {
        let expr = self.expr(expr_id);
        match &expr.kind {
            ExprIr::Literal { .. } | ExprIr::VariableReference { .. } => true,
            ExprIr::Swizzle { base, .. } => self.is_trivial_expression(*base),
            ExprIr::Prefix { op, operand } => match op {
                OperatorKind::Plus
                | OperatorKind::Minus
                | OperatorKind::LogicalNot
                | OperatorKind::BitwiseNot => self.is_trivial_expression(*operand),
                _ => false,
            },
            ExprIr::FieldAccess { base, .. } => self.is_trivial_expression(*base),
            ExprIr::Index { base, index } => {
                let idx_is_int_lit = matches!(
                    self.expr(*index).kind,
                    ExprIr::Literal {
                        value: LiteralValue::Int(_)
                    }
                );
                idx_is_int_lit && self.is_trivial_expression(*base)
            }
            ExprIr::ConstructorArray { .. } | ExprIr::ConstructorStruct { .. } => {
                self.ty(expr.expr_type).slot_count <= 4 && self.is_compile_time_constant(expr_id)
            }
            ExprIr::ConstructorArrayCast { .. } | ExprIr::ConstructorMatrixResize { .. } => false,
            ExprIr::ConstructorCompound { .. } => self.is_compile_time_constant(expr_id),
            ExprIr::ConstructorCompoundCast { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. } => self.is_trivial_expression(*arg),
            _ => false,
        }
    }

    /// Exact port of `Analysis::HasSideEffects(const Expression&)`.
    pub fn has_side_effects(&self, expr_id: ExprId) -> bool {
        match &self.expr(expr_id).kind {
            ExprIr::FunctionCall { func, args, .. } => {
                if (self.func(*func).modifier_flags & modifier_flag::PURE) == 0 {
                    return true;
                }
                args.iter().any(|&a| self.has_side_effects(a))
            }
            ExprIr::Prefix { op, operand } => {
                if matches!(op, OperatorKind::PlusPlus | OperatorKind::MinusMinus) {
                    return true;
                }
                self.has_side_effects(*operand)
            }
            ExprIr::Binary { op, left, right } => {
                if op.is_assignment() {
                    return true;
                }
                self.has_side_effects(*left) || self.has_side_effects(*right)
            }
            ExprIr::Postfix { .. } => true,
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorCompound { args, .. }
            | ExprIr::ConstructorStruct { args, .. } => {
                args.iter().any(|&a| self.has_side_effects(a))
            }
            ExprIr::ConstructorArrayCast { arg, .. }
            | ExprIr::ConstructorCompoundCast { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. } => self.has_side_effects(*arg),
            ExprIr::FieldAccess { base, .. } | ExprIr::Swizzle { base, .. } => {
                self.has_side_effects(*base)
            }
            ExprIr::Index { base, index } => {
                self.has_side_effects(*base) || self.has_side_effects(*index)
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.has_side_effects(*test)
                    || self.has_side_effects(*if_true)
                    || self.has_side_effects(*if_false)
            }
            ExprIr::Empty
            | ExprIr::Literal { .. }
            | ExprIr::Setting { .. }
            | ExprIr::VariableReference { .. } => false,
        }
    }

    /// Exact port of `Analysis::SwitchCaseContainsUnconditionalExit(const SwitchCase&)`.
    pub fn switch_case_contains_unconditional_exit(&self, stmt_id: StmtId) -> bool {
        self.stmt_contains_exit(stmt_id, false, 0, 0, 0)
    }

    fn stmt_contains_exit(
        &self,
        stmt_id: StmtId,
        conditional_exits: bool,
        in_conditional: i32,
        in_loop: i32,
        in_switch: i32,
    ) -> bool {
        match &self.stmt(stmt_id).kind {
            StmtIr::Block { children, .. } => children.iter().any(|&c| {
                self.stmt_contains_exit(c, conditional_exits, in_conditional, in_loop, in_switch)
            }),
            StmtIr::Return { .. } => {
                if conditional_exits {
                    in_conditional > 0
                } else {
                    in_conditional == 0
                }
            }
            StmtIr::Continue => {
                in_loop == 0
                    && if conditional_exits {
                        in_conditional > 0
                    } else {
                        in_conditional == 0
                    }
            }
            StmtIr::Break => {
                in_loop == 0
                    && in_switch == 0
                    && if conditional_exits {
                        in_conditional > 0
                    } else {
                        in_conditional == 0
                    }
            }
            StmtIr::If {
                if_true, if_false, ..
            } => {
                if self.stmt_contains_exit(
                    *if_true,
                    conditional_exits,
                    in_conditional + 1,
                    in_loop,
                    in_switch,
                ) {
                    return true;
                }
                if let Some(f) = if_false {
                    if self.stmt_contains_exit(
                        *f,
                        conditional_exits,
                        in_conditional + 1,
                        in_loop,
                        in_switch,
                    ) {
                        return true;
                    }
                }
                false
            }
            StmtIr::For { init, body, .. } => {
                if let Some(i) = init {
                    if self.stmt_contains_exit(
                        *i,
                        conditional_exits,
                        in_conditional + 1,
                        in_loop + 1,
                        in_switch,
                    ) {
                        return true;
                    }
                }
                self.stmt_contains_exit(
                    *body,
                    conditional_exits,
                    in_conditional + 1,
                    in_loop + 1,
                    in_switch,
                )
            }
            StmtIr::Do { stmt, .. } => self.stmt_contains_exit(
                *stmt,
                conditional_exits,
                in_conditional + 1,
                in_loop + 1,
                in_switch,
            ),
            StmtIr::Switch { cases, .. } => cases.iter().any(|c| {
                self.stmt_contains_exit(
                    c.stmt,
                    conditional_exits,
                    in_conditional,
                    in_loop,
                    in_switch + 1,
                )
            }),
            StmtIr::Discard | StmtIr::Expression { .. } | StmtIr::Nop | StmtIr::VarDeclaration { .. } => {
                false
            }
        }
    }

    /// Computes write counts for any variable whose `write_count < 0` (useful for unit tests
    /// constructing `ProgramIr` directly in Rust without a C++ `ProgramUsage`).
    pub fn ensure_write_counts(&mut self) {
        if self.vars.iter().all(|v| v.write_count >= 0) {
            return;
        }
        let mut counts = vec![0i32; self.vars.len()];
        let elem_ids: Vec<ElementId> = self.all_elements().collect();
        for eid in elem_ids {
            match self.element(eid).clone() {
                ProgramElementIr::Function { body, .. } => {
                    self.count_writes_stmt(body, &mut counts);
                }
                ProgramElementIr::GlobalVar { decl, .. } => {
                    self.count_writes_stmt(decl, &mut counts);
                }
                _ => {}
            }
        }
        for (i, v) in self.vars.iter_mut().enumerate() {
            if v.write_count < 0 {
                v.write_count = counts[i];
            }
        }
    }

    fn count_writes_stmt(&self, stmt_id: StmtId, counts: &mut [i32]) {
        match &self.stmt(stmt_id).kind {
            StmtIr::Block { children, .. } => {
                for &c in children {
                    self.count_writes_stmt(c, counts);
                }
            }
            StmtIr::Do { stmt, test } => {
                self.count_writes_stmt(*stmt, counts);
                self.count_writes_expr(*test, counts);
            }
            StmtIr::Expression { expr } => {
                self.count_writes_expr(*expr, counts);
            }
            StmtIr::For {
                init,
                test,
                next,
                body,
                ..
            } => {
                if let Some(s) = init {
                    self.count_writes_stmt(*s, counts);
                }
                if let Some(e) = test {
                    self.count_writes_expr(*e, counts);
                }
                if let Some(e) = next {
                    self.count_writes_expr(*e, counts);
                }
                self.count_writes_stmt(*body, counts);
            }
            StmtIr::If {
                test,
                if_true,
                if_false,
            } => {
                self.count_writes_expr(*test, counts);
                self.count_writes_stmt(*if_true, counts);
                if let Some(s) = if_false {
                    self.count_writes_stmt(*s, counts);
                }
            }
            StmtIr::Return { expr } => {
                if let Some(e) = expr {
                    self.count_writes_expr(*e, counts);
                }
            }
            StmtIr::Switch { value, cases } => {
                self.count_writes_expr(*value, counts);
                for c in cases {
                    self.count_writes_stmt(c.stmt, counts);
                }
            }
            StmtIr::VarDeclaration { var, value, .. } => {
                if let Some(e) = value {
                    counts[*var as usize] += 1;
                    self.count_writes_expr(*e, counts);
                }
            }
            StmtIr::Break | StmtIr::Continue | StmtIr::Discard | StmtIr::Nop => {}
        }
    }

    fn count_writes_expr(&self, expr_id: ExprId, counts: &mut [i32]) {
        match &self.expr(expr_id).kind {
            ExprIr::VariableReference { var, ref_kind } => {
                if matches!(
                    ref_kind,
                    VariableRefKind::Write | VariableRefKind::ReadWrite | VariableRefKind::Pointer
                ) {
                    counts[*var as usize] += 1;
                }
            }
            ExprIr::Binary { left, right, .. } => {
                self.count_writes_expr(*left, counts);
                self.count_writes_expr(*right, counts);
            }
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorCompound { args, .. }
            | ExprIr::ConstructorStruct { args, .. }
            | ExprIr::FunctionCall { args, .. } => {
                for &a in args {
                    self.count_writes_expr(a, counts);
                }
            }
            ExprIr::ConstructorArrayCast { arg, .. }
            | ExprIr::ConstructorCompoundCast { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. } => {
                self.count_writes_expr(*arg, counts);
            }
            ExprIr::FieldAccess { base, .. } | ExprIr::Swizzle { base, .. } => {
                self.count_writes_expr(*base, counts);
            }
            ExprIr::Index { base, index } => {
                self.count_writes_expr(*base, counts);
                self.count_writes_expr(*index, counts);
            }
            ExprIr::Prefix { operand, .. } | ExprIr::Postfix { operand, .. } => {
                self.count_writes_expr(*operand, counts);
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.count_writes_expr(*test, counts);
                self.count_writes_expr(*if_true, counts);
                self.count_writes_expr(*if_false, counts);
            }
            ExprIr::Empty | ExprIr::Literal { .. } | ExprIr::Setting { .. } => {}
        }
    }
}
