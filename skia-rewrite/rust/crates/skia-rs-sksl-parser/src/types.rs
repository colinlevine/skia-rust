//! Shared `#[repr(C)]` enum discriminants, bitflag constants, and POD structs
//! matching Skia's C++ SkSL frontend headers 1:1.
//!
//! Every enum discriminant and `#[repr(C)]` struct layout here is verified at
//! compile time by `static_assert`s in `skia-rewrite/src/rust_bridge/SkSL*_rust.cpp`.

/// Mirrors `SkSL::Token::Kind` in `src/sksl/SkSLLexer.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    EndOfFile = 0,
    FloatLiteral = 1,
    IntLiteral = 2,
    BadOctal = 3,
    TrueLiteral = 4,
    FalseLiteral = 5,
    If = 6,
    Else = 7,
    For = 8,
    While = 9,
    Do = 10,
    Switch = 11,
    Case = 12,
    Default = 13,
    Break = 14,
    Continue = 15,
    Discard = 16,
    Return = 17,
    In = 18,
    Out = 19,
    InOut = 20,
    Uniform = 21,
    Const = 22,
    Flat = 23,
    NoPerspective = 24,
    Inline = 25,
    NoInline = 26,
    Pure = 27,
    ReadOnly = 28,
    WriteOnly = 29,
    Buffer = 30,
    Struct = 31,
    Layout = 32,
    Highp = 33,
    Mediump = 34,
    Lowp = 35,
    Es3 = 36,
    Export = 37,
    Workgroup = 38,
    PixelLocal = 39,
    Reserved = 40,
    PrivateIdentifier = 41,
    Identifier = 42,
    Directive = 43,
    LParen = 44,
    RParen = 45,
    LBrace = 46,
    RBrace = 47,
    LBracket = 48,
    RBracket = 49,
    Dot = 50,
    Comma = 51,
    PlusPlus = 52,
    MinusMinus = 53,
    Plus = 54,
    Minus = 55,
    Star = 56,
    Slash = 57,
    Percent = 58,
    Shl = 59,
    Shr = 60,
    BitwiseOr = 61,
    BitwiseXor = 62,
    BitwiseAnd = 63,
    BitwiseNot = 64,
    LogicalOr = 65,
    LogicalXor = 66,
    LogicalAnd = 67,
    LogicalNot = 68,
    Question = 69,
    Colon = 70,
    Eq = 71,
    EqEq = 72,
    Neq = 73,
    Gt = 74,
    Lt = 75,
    GtEq = 76,
    LtEq = 77,
    PlusEq = 78,
    MinusEq = 79,
    StarEq = 80,
    SlashEq = 81,
    PercentEq = 82,
    ShlEq = 83,
    ShrEq = 84,
    BitwiseOrEq = 85,
    BitwiseXorEq = 86,
    BitwiseAndEq = 87,
    Semicolon = 88,
    Whitespace = 89,
    LineComment = 90,
    BlockComment = 91,
    Invalid = 92,
    None = 93,
}

impl TokenKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::EndOfFile),
            1 => Some(Self::FloatLiteral),
            2 => Some(Self::IntLiteral),
            3 => Some(Self::BadOctal),
            4 => Some(Self::TrueLiteral),
            5 => Some(Self::FalseLiteral),
            6 => Some(Self::If),
            7 => Some(Self::Else),
            8 => Some(Self::For),
            9 => Some(Self::While),
            10 => Some(Self::Do),
            11 => Some(Self::Switch),
            12 => Some(Self::Case),
            13 => Some(Self::Default),
            14 => Some(Self::Break),
            15 => Some(Self::Continue),
            16 => Some(Self::Discard),
            17 => Some(Self::Return),
            18 => Some(Self::In),
            19 => Some(Self::Out),
            20 => Some(Self::InOut),
            21 => Some(Self::Uniform),
            22 => Some(Self::Const),
            23 => Some(Self::Flat),
            24 => Some(Self::NoPerspective),
            25 => Some(Self::Inline),
            26 => Some(Self::NoInline),
            27 => Some(Self::Pure),
            28 => Some(Self::ReadOnly),
            29 => Some(Self::WriteOnly),
            30 => Some(Self::Buffer),
            31 => Some(Self::Struct),
            32 => Some(Self::Layout),
            33 => Some(Self::Highp),
            34 => Some(Self::Mediump),
            35 => Some(Self::Lowp),
            36 => Some(Self::Es3),
            37 => Some(Self::Export),
            38 => Some(Self::Workgroup),
            39 => Some(Self::PixelLocal),
            40 => Some(Self::Reserved),
            41 => Some(Self::PrivateIdentifier),
            42 => Some(Self::Identifier),
            43 => Some(Self::Directive),
            44 => Some(Self::LParen),
            45 => Some(Self::RParen),
            46 => Some(Self::LBrace),
            47 => Some(Self::RBrace),
            48 => Some(Self::LBracket),
            49 => Some(Self::RBracket),
            50 => Some(Self::Dot),
            51 => Some(Self::Comma),
            52 => Some(Self::PlusPlus),
            53 => Some(Self::MinusMinus),
            54 => Some(Self::Plus),
            55 => Some(Self::Minus),
            56 => Some(Self::Star),
            57 => Some(Self::Slash),
            58 => Some(Self::Percent),
            59 => Some(Self::Shl),
            60 => Some(Self::Shr),
            61 => Some(Self::BitwiseOr),
            62 => Some(Self::BitwiseXor),
            63 => Some(Self::BitwiseAnd),
            64 => Some(Self::BitwiseNot),
            65 => Some(Self::LogicalOr),
            66 => Some(Self::LogicalXor),
            67 => Some(Self::LogicalAnd),
            68 => Some(Self::LogicalNot),
            69 => Some(Self::Question),
            70 => Some(Self::Colon),
            71 => Some(Self::Eq),
            72 => Some(Self::EqEq),
            73 => Some(Self::Neq),
            74 => Some(Self::Gt),
            75 => Some(Self::Lt),
            76 => Some(Self::GtEq),
            77 => Some(Self::LtEq),
            78 => Some(Self::PlusEq),
            79 => Some(Self::MinusEq),
            80 => Some(Self::StarEq),
            81 => Some(Self::SlashEq),
            82 => Some(Self::PercentEq),
            83 => Some(Self::ShlEq),
            84 => Some(Self::ShrEq),
            85 => Some(Self::BitwiseOrEq),
            86 => Some(Self::BitwiseXorEq),
            87 => Some(Self::BitwiseAndEq),
            88 => Some(Self::Semicolon),
            89 => Some(Self::Whitespace),
            90 => Some(Self::LineComment),
            91 => Some(Self::BlockComment),
            92 => Some(Self::Invalid),
            93 => Some(Self::None),
            _ => Option::None,
        }
    }
}

/// Mirrors `SkSL::Token` in `src/sksl/SkSLLexer.h`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawToken {
    pub kind: i32,
    pub offset: i32,
    pub length: i32,
}

impl RawToken {
    pub const NONE: Self = Self {
        kind: TokenKind::None as i32,
        offset: -1,
        length: -1,
    };

    pub fn token_kind(self) -> TokenKind {
        TokenKind::from_i32(self.kind).unwrap_or(TokenKind::Invalid)
    }
}

/// Mirrors `SkSL::OperatorKind` in `src/sksl/SkSLOperator.h`.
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
                | Self::BitwiseAndEq
                | Self::BitwiseOrEq
                | Self::BitwiseXorEq
        )
    }
}

/// Mirrors `SkSL::Type::TypeKind` in `src/sksl/ir/SkSLType.h`.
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
    pub fn from_i8(v: i8) -> Option<Self> {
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

    pub fn is_scalar(self) -> bool {
        matches!(self, Self::Scalar | Self::Literal)
    }

    pub fn is_vector(self) -> bool {
        self == Self::Vector
    }

    pub fn is_matrix(self) -> bool {
        self == Self::Matrix
    }

    pub fn is_array(self) -> bool {
        self == Self::Array
    }

    pub fn is_struct(self) -> bool {
        self == Self::Struct
    }

    pub fn is_vec_or_mat(self) -> bool {
        matches!(self, Self::Vector | Self::Matrix)
    }
}

/// Mirrors `SkSL::Type::NumberKind` in `src/sksl/ir/SkSLType.h`.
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
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Signed),
            2 => Some(Self::Unsigned),
            3 => Some(Self::Boolean),
            4 => Some(Self::Nonnumeric),
            _ => None,
        }
    }

    pub fn is_number(self) -> bool {
        matches!(self, Self::Float | Self::Signed | Self::Unsigned)
    }

    pub fn is_float(self) -> bool {
        self == Self::Float
    }
}

/// Mirrors `SkSL::ProgramKind` in `src/sksl/SkSLProgramKind.h`.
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

    pub fn is_fragment(self) -> bool {
        matches!(self, Self::Fragment | Self::GraphiteFragment)
    }

    pub fn is_vertex(self) -> bool {
        matches!(self, Self::Vertex | Self::GraphiteVertex)
    }

    pub fn is_compute(self) -> bool {
        self == Self::Compute
    }

    pub fn is_runtime_effect(self) -> bool {
        matches!(
            self,
            Self::RuntimeColorFilter
                | Self::RuntimeShader
                | Self::RuntimeBlender
                | Self::PrivateRuntimeColorFilter
                | Self::PrivateRuntimeShader
                | Self::PrivateRuntimeBlender
                | Self::MeshVertex
                | Self::MeshFragment
        )
    }

    pub fn allows_private_identifiers(self) -> bool {
        !matches!(
            self,
            Self::RuntimeColorFilter
                | Self::RuntimeShader
                | Self::RuntimeBlender
                | Self::MeshVertex
                | Self::MeshFragment
        )
    }

    pub fn allows_unsized_arrays(self) -> bool {
        self.is_compute() || self.is_fragment() || self.is_vertex()
    }
}

/// Mirrors `SkSL::ModuleType` in `src/sksl/SkSLModule.h`.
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

/// Mirrors `SkSL::Version` in `include/sksl/SkSLVersion.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Version {
    V100 = 0,
    V300 = 1,
}

/// Mirrors `SkSL::Compiler::OverrideFlag` in `src/sksl/SkSLCompiler.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverrideFlag {
    Default = 0,
    Off = 1,
    On = 2,
}

impl OverrideFlag {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Off,
            2 => Self::On,
            _ => Self::Default,
        }
    }
}

/// Mirrors `SkSL::Analysis::ReturnComplexity` in `src/sksl/SkSLAnalysis.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReturnComplexity {
    SingleSafeReturn = 0,
    ScopedReturns = 1,
    EarlyReturns = 2,
}

impl ReturnComplexity {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::SingleSafeReturn,
            1 => Self::ScopedReturns,
            _ => Self::EarlyReturns,
        }
    }
}

/// Mirrors `SkSL::Expression::ComparisonResult` in `src/sksl/ir/SkSLExpression.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComparisonResult {
    Unknown = -1,
    NotEqual = 0,
    Equal = 1,
}

impl ComparisonResult {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::NotEqual,
            1 => Self::Equal,
            _ => Self::Unknown,
        }
    }
}

/// Mirrors `SkSL::ProgramElementKind` in `src/sksl/ir/SkSLIRNode.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

/// Mirrors `SkSL::SymbolKind` in `src/sksl/ir/SkSLIRNode.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    External = 7,
    Field = 8,
    FunctionDeclaration = 9,
    Type = 10,
    Variable = 11,
}

/// Mirrors `SkSL::StatementKind` in `src/sksl/ir/SkSLIRNode.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatementKind {
    Block = 12,
    Break = 13,
    Continue = 14,
    Discard = 15,
    Do = 16,
    Expression = 17,
    For = 18,
    If = 19,
    Nop = 20,
    Return = 21,
    Switch = 22,
    SwitchCase = 23,
    VarDeclaration = 24,
}

impl StatementKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            12 => Some(Self::Block),
            13 => Some(Self::Break),
            14 => Some(Self::Continue),
            15 => Some(Self::Discard),
            16 => Some(Self::Do),
            17 => Some(Self::Expression),
            18 => Some(Self::For),
            19 => Some(Self::If),
            20 => Some(Self::Nop),
            21 => Some(Self::Return),
            22 => Some(Self::Switch),
            23 => Some(Self::SwitchCase),
            24 => Some(Self::VarDeclaration),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::ExpressionKind` in `src/sksl/ir/SkSLIRNode.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpressionKind {
    Binary = 25,
    ChildCall = 26,
    ConstructorArray = 27,
    ConstructorArrayCast = 28,
    ConstructorCompound = 29,
    ConstructorCompoundCast = 30,
    ConstructorDiagonalMatrix = 31,
    ConstructorMatrixResize = 32,
    ConstructorScalarCast = 33,
    ConstructorSplat = 34,
    ConstructorStruct = 35,
    Empty = 36,
    FieldAccess = 37,
    FunctionReference = 38,
    FunctionCall = 39,
    Index = 40,
    Literal = 41,
    MethodReference = 42,
    Poison = 43,
    Postfix = 44,
    Prefix = 45,
    Setting = 46,
    Swizzle = 47,
    Ternary = 48,
    TypeReference = 49,
    VariableReference = 50,
}

impl ExpressionKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            25 => Some(Self::Binary),
            26 => Some(Self::ChildCall),
            27 => Some(Self::ConstructorArray),
            28 => Some(Self::ConstructorArrayCast),
            29 => Some(Self::ConstructorCompound),
            30 => Some(Self::ConstructorCompoundCast),
            31 => Some(Self::ConstructorDiagonalMatrix),
            32 => Some(Self::ConstructorMatrixResize),
            33 => Some(Self::ConstructorScalarCast),
            34 => Some(Self::ConstructorSplat),
            35 => Some(Self::ConstructorStruct),
            36 => Some(Self::Empty),
            37 => Some(Self::FieldAccess),
            38 => Some(Self::FunctionReference),
            39 => Some(Self::FunctionCall),
            40 => Some(Self::Index),
            41 => Some(Self::Literal),
            42 => Some(Self::MethodReference),
            43 => Some(Self::Poison),
            44 => Some(Self::Postfix),
            45 => Some(Self::Prefix),
            46 => Some(Self::Setting),
            47 => Some(Self::Swizzle),
            48 => Some(Self::Ternary),
            49 => Some(Self::TypeReference),
            50 => Some(Self::VariableReference),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::Block::Kind` in `src/sksl/ir/SkSLBlock.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    UnbracedBlock = 0,
    BracedScope = 1,
    CompoundStatement = 2,
}

/// Mirrors `SkSL::VariableStorage` in `src/sksl/ir/SkSLVariable.h`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

/// Mirrors `SkSL::VariableRefKind` in `src/sksl/ir/SkSLVariableReference.h`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableRefKind {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    Pointer = 3,
}

/// Mirrors `SkSL::ModifierFlag` bitmask constants in `src/sksl/ir/SkSLModifierFlags.h`.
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

    /// Exact port of `ModifierFlags::description()` for duplicate flag error messages.
    pub fn description(flags: i32) -> String {
        let mut s = String::new();
        let pairs: &[(i32, &str)] = &[
            (EXPORT, "$export "),
            (ES3, "$es3 "),
            (PURE, "$pure "),
            (INLINE, "inline "),
            (NO_INLINE, "noinline "),
            (FLAT, "flat "),
            (NO_PERSPECTIVE, "noperspective "),
            (CONST, "const "),
            (UNIFORM, "uniform "),
            (IN | OUT, "inout "),
            (HIGHP, "highp "),
            (MEDIUMP, "mediump "),
            (LOWP, "lowp "),
            (READ_ONLY, "readonly "),
            (WRITE_ONLY, "writeonly "),
            (BUFFER, "buffer "),
            (PIXEL_LOCAL, "pixel_local "),
            (WORKGROUP, "workgroup "),
        ];
        // Handle IN / OUT specially to match `ModifierFlags::paddedDescription()`
        let has_in = (flags & IN) != 0;
        let has_out = (flags & OUT) != 0;
        for &(bit, name) in pairs {
            if bit == (IN | OUT) {
                if has_in && has_out {
                    s.push_str("inout ");
                } else if has_in {
                    s.push_str("in ");
                } else if has_out {
                    s.push_str("out ");
                }
            } else if (flags & bit) != 0 {
                s.push_str(name);
            }
        }
        if s.ends_with(' ') {
            s.pop();
        }
        s
    }
}

/// Mirrors `SkSL::LayoutFlag` bitmask constants in `src/sksl/ir/SkSLLayout.h`.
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

/// Mirrors `SkSL::Position::kMaxOffset`.
pub const POSITION_MAX_OFFSET: usize = 0x7F_FFFF;

/// Mirrors `SkSL::kDefaultInlineThreshold`.
pub const DEFAULT_INLINE_THRESHOLD: i32 = 50;

/// Mirrors `kMaxParseDepth` in `SkSLParser.cpp`.
pub const MAX_PARSE_DEPTH: i32 = 50;

/// Mirrors `kInlinedStatementLimit` in `SkSLInliner.cpp`.
pub const INLINED_STATEMENT_LIMIT: i32 = 2500;

/// Explicit `#[repr(C)]` representation of `SkSL::Position` (unpacked for FFI safety).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfiPosition {
    pub start_offset: i32,
    pub end_offset: i32,
}

impl FfiPosition {
    pub const INVALID: Self = Self {
        start_offset: -1,
        end_offset: -1,
    };

    pub fn range(start: i32, end: i32) -> Self {
        let len = (end - start).clamp(0, 0xFF);
        Self {
            start_offset: start,
            end_offset: start + len,
        }
    }

    pub fn valid(self) -> bool {
        self.start_offset != -1
    }

    pub fn range_through(self, end: Self) -> Self {
        if !self.valid() || !end.valid() {
            return self;
        }
        Self::range(self.start_offset, end.end_offset)
    }

    pub fn after(self) -> Self {
        Self::range(self.end_offset, self.end_offset + 1)
    }
}

/// Mirrors `SkSL::Layout` fields for FFI.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfiLayout {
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

impl Default for FfiLayout {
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

/// Mirrors `SkSL::Modifiers` for FFI.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfiModifiers {
    pub pos: FfiPosition,
    pub layout: FfiLayout,
    pub flags: i32,
}

impl Default for FfiModifiers {
    fn default() -> Self {
        Self {
            pos: FfiPosition::INVALID,
            layout: FfiLayout::default(),
            flags: modifier_flag::NONE,
        }
    }
}
