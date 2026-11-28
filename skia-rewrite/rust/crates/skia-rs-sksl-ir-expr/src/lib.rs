#![forbid(unsafe_code)]

//! Safe Rust implementation of SkSL IR Expressions, Access/Swizzle, Functions,
//! Intrinsic Constant Evaluation, and Constructors (Phase 3 Module P3.3).
//!
//! Replaces 23 C++ files under `src/sksl/ir/`:
//! - `SkSLExpression.cpp`, `SkSLLiteral.cpp`
//! - `SkSLBinaryExpression.cpp`, `SkSLPrefixExpression.cpp`, `SkSLPostfixExpression.cpp`,
//!   `SkSLTernaryExpression.cpp`
//! - `SkSLFieldAccess.cpp`, `SkSLIndexExpression.cpp`, `SkSLSwizzle.cpp`, `SkSLChildCall.cpp`
//! - `SkSLFunctionCall.cpp`, `SkSLFunctionDeclaration.cpp`, `SkSLFunctionDefinition.cpp`
//! - `SkSLConstructor.cpp`, `SkSLConstructorArray.cpp`, `SkSLConstructorArrayCast.cpp`,
//!   `SkSLConstructorCompound.cpp`, `SkSLConstructorCompoundCast.cpp`,
//!   `SkSLConstructorDiagonalMatrix.cpp`, `SkSLConstructorMatrixResize.cpp`,
//!   `SkSLConstructorScalarCast.cpp`, `SkSLConstructorSplat.cpp`, `SkSLConstructorStruct.cpp`

pub mod access_swizzle;
pub mod constructors;
pub mod functions;
pub mod literal;
pub mod ops_expr;

/// Hard upper limit on variable slots allowed in a function/global scope (`SkSL::kVariableSlotLimit`).
pub const VARIABLE_SLOT_LIMIT: usize = 100_000;

/// Unsized array sentinel (`SkSL::Type::kUnsizedArray`).
pub const UNSIZED_ARRAY: i32 = -1;

// ============================================================================
// Shared SkSL enum definitions matching C++ discriminants exactly
// ============================================================================

/// Mirrors `SkSL::OperatorKind` (`uint8_t`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    pub fn is_only_valid_for_integral_types(self) -> bool {
        matches!(
            self,
            Self::Shl
                | Self::Shr
                | Self::BitwiseAnd
                | Self::BitwiseOr
                | Self::BitwiseXor
                | Self::Percent
                | Self::ShlEq
                | Self::ShrEq
                | Self::BitwiseAndEq
                | Self::BitwiseOrEq
                | Self::BitwiseXorEq
                | Self::PercentEq
        )
    }

    pub fn is_allowed_in_strict_es2_mode(self) -> bool {
        !self.is_only_valid_for_integral_types()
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
            | Self::BitwiseOrEq
            | Self::BitwiseXorEq => OperatorPrecedence::Assignment,
            Self::Comma => OperatorPrecedence::Sequence,
            Self::LogicalNot | Self::BitwiseNot | Self::PlusPlus | Self::MinusMinus => {
                OperatorPrecedence::Prefix
            }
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
        match self {
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Slash => "/",
            Self::Percent => "%",
            Self::Shl => "<<",
            Self::Shr => ">>",
            Self::LogicalNot => "!",
            Self::LogicalAnd => "&&",
            Self::LogicalOr => "||",
            Self::LogicalXor => "^^",
            Self::BitwiseNot => "~",
            Self::BitwiseAnd => "&",
            Self::BitwiseOr => "|",
            Self::BitwiseXor => "^",
            Self::Eq => "=",
            Self::EqEq => "==",
            Self::Neq => "!=",
            Self::Lt => "<",
            Self::Gt => ">",
            Self::LtEq => "<=",
            Self::GtEq => ">=",
            Self::PlusEq => "+=",
            Self::MinusEq => "-=",
            Self::StarEq => "*=",
            Self::SlashEq => "/=",
            Self::PercentEq => "%=",
            Self::ShlEq => "<<=",
            Self::ShrEq => ">>=",
            Self::BitwiseAndEq => "&=",
            Self::BitwiseOrEq => "|=",
            Self::BitwiseXorEq => "^=",
            Self::PlusPlus => "++",
            Self::MinusMinus => "--",
            Self::Comma => ",",
        }
    }
}

/// Mirrors `SkSL::OperatorPrecedence` (`uint8_t`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Parentheses),
            2 => Some(Self::Postfix),
            3 => Some(Self::Prefix),
            4 => Some(Self::Multiplicative),
            5 => Some(Self::Additive),
            6 => Some(Self::Shift),
            7 => Some(Self::Relational),
            8 => Some(Self::Equality),
            9 => Some(Self::BitwiseAnd),
            10 => Some(Self::BitwiseXor),
            11 => Some(Self::BitwiseOr),
            12 => Some(Self::LogicalAnd),
            13 => Some(Self::LogicalXor),
            14 => Some(Self::LogicalOr),
            15 => Some(Self::Ternary),
            16 => Some(Self::Assignment),
            17 => Some(Self::Sequence),
            18 => Some(Self::Statement),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::Type::TypeKind` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
}

/// Mirrors `SkSL::Type::NumberKind` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    pub fn is_integer(self) -> bool {
        matches!(self, Self::Signed | Self::Unsigned)
    }

    pub fn is_number(self) -> bool {
        matches!(self, Self::Float | Self::Signed | Self::Unsigned)
    }
}

/// Mirrors `SkSL::ProgramKind` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    pub fn is_runtime_shader(self) -> bool {
        matches!(self, Self::RuntimeShader | Self::PrivateRuntimeShader)
    }

    pub fn is_runtime_color_filter(self) -> bool {
        matches!(
            self,
            Self::RuntimeColorFilter | Self::PrivateRuntimeColorFilter
        )
    }

    pub fn is_runtime_blender(self) -> bool {
        matches!(self, Self::RuntimeBlender | Self::PrivateRuntimeBlender)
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
}

/// Mirrors `SkSL::ExpressionKind` (`int`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// Mirrors `SkSL::StatementKind` (`int`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// Mirrors `SkSL::Expression::ComparisonResult`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComparisonResult {
    Unknown = -1,
    NotEqual = 0,
    Equal = 1,
}

/// Mirrors `SkSL::SwizzleComponent::Type` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::X),
            1 => Some(Self::Y),
            2 => Some(Self::Z),
            3 => Some(Self::W),
            4 => Some(Self::R),
            5 => Some(Self::G),
            6 => Some(Self::B),
            7 => Some(Self::A),
            8 => Some(Self::S),
            9 => Some(Self::T),
            10 => Some(Self::P),
            11 => Some(Self::Q),
            12 => Some(Self::UL),
            13 => Some(Self::UT),
            14 => Some(Self::UR),
            15 => Some(Self::UB),
            16 => Some(Self::Zero),
            17 => Some(Self::One),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::FieldAccessOwnerKind` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldAccessOwnerKind {
    Default = 0,
    AnonymousInterfaceBlock = 1,
}

/// Mirrors `SkSL::VariableStorage` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

impl VariableStorage {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Global),
            1 => Some(Self::InterfaceBlock),
            2 => Some(Self::Local),
            3 => Some(Self::Parameter),
            _ => None,
        }
    }
}

/// Mirrors `SkSL::VariableRefKind` (`int8_t`).
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VariableRefKind {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    Pointer = 3,
}

/// Mirrors `SkSL::ModifierFlag` bitmask values.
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

/// Mirrors `SkSL::LayoutFlag` bitmask values.
pub mod layout_flag {
    pub const NONE: i32 = 0;
    pub const RGBA8: i32 = 1 << 17;
    pub const RGBA32F: i32 = 1 << 18;
    pub const R32F: i32 = 1 << 19;
    pub const ALL_PIXEL_FORMATS: i32 = RGBA8 | RGBA32F | R32F;
}

/// Mirrors `SkSL::CoercionCost`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoercionCost {
    pub normal_cost: i32,
    pub narrowing_cost: i32,
    pub impossible: bool,
}

impl CoercionCost {
    pub const fn free() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    pub const fn normal(cost: i32) -> Self {
        Self {
            normal_cost: cost,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    pub const fn narrowing(cost: i32) -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: cost,
            impossible: false,
        }
    }

    pub const fn impossible() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: true,
        }
    }

    pub const fn add(self, rhs: Self) -> Self {
        if self.impossible || rhs.impossible {
            Self::impossible()
        } else {
            Self {
                normal_cost: self.normal_cost + rhs.normal_cost,
                narrowing_cost: self.narrowing_cost + rhs.narrowing_cost,
                impossible: false,
            }
        }
    }

    pub fn le(self, rhs: Self) -> bool {
        (self.impossible, self.narrowing_cost, self.normal_cost)
            <= (rhs.impossible, rhs.narrowing_cost, rhs.normal_cost)
    }
}

/// Mirrors `SkSL::IntrinsicKind` (`int8_t`) from `src/sksl/SkSLIntrinsicList.h`.
#[repr(i8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            -1 => Some(Self::NotIntrinsic),
            0 => Some(Self::Abs),
            1 => Some(Self::Acosh),
            2 => Some(Self::Acos),
            3 => Some(Self::All),
            4 => Some(Self::Any),
            5 => Some(Self::Asinh),
            6 => Some(Self::Asin),
            7 => Some(Self::Atanh),
            8 => Some(Self::Atan),
            9 => Some(Self::AtomicAdd),
            10 => Some(Self::AtomicLoad),
            11 => Some(Self::AtomicMax),
            12 => Some(Self::AtomicMin),
            13 => Some(Self::AtomicStore),
            14 => Some(Self::BitCount),
            15 => Some(Self::Ceil),
            16 => Some(Self::Clamp),
            17 => Some(Self::Cosh),
            18 => Some(Self::Cos),
            19 => Some(Self::Cross),
            20 => Some(Self::Degrees),
            21 => Some(Self::Determinant),
            22 => Some(Self::DFdx),
            23 => Some(Self::DFdy),
            24 => Some(Self::Distance),
            25 => Some(Self::Dot),
            26 => Some(Self::Equal),
            27 => Some(Self::Eval),
            28 => Some(Self::Exp2),
            29 => Some(Self::Exp),
            30 => Some(Self::Faceforward),
            31 => Some(Self::FindLSB),
            32 => Some(Self::FindMSB),
            33 => Some(Self::FloatBitsToInt),
            34 => Some(Self::FloatBitsToUint),
            35 => Some(Self::Floor),
            36 => Some(Self::Fma),
            37 => Some(Self::Fract),
            38 => Some(Self::Frexp),
            39 => Some(Self::FromLinearSrgb),
            40 => Some(Self::Fwidth),
            41 => Some(Self::GreaterThanEqual),
            42 => Some(Self::GreaterThan),
            43 => Some(Self::IntBitsToFloat),
            44 => Some(Self::Inversesqrt),
            45 => Some(Self::Inverse),
            46 => Some(Self::Isinf),
            47 => Some(Self::Isnan),
            48 => Some(Self::Ldexp),
            49 => Some(Self::Length),
            50 => Some(Self::LessThanEqual),
            51 => Some(Self::LessThan),
            52 => Some(Self::Log2),
            53 => Some(Self::Log),
            54 => Some(Self::MatrixCompMult),
            55 => Some(Self::MatrixInverse),
            56 => Some(Self::Max),
            57 => Some(Self::Min),
            58 => Some(Self::Mix),
            59 => Some(Self::Modf),
            60 => Some(Self::Mod),
            61 => Some(Self::Normalize),
            62 => Some(Self::NotEqual),
            63 => Some(Self::Not),
            64 => Some(Self::OuterProduct),
            65 => Some(Self::PackHalf2x16),
            66 => Some(Self::PackSnorm2x16),
            67 => Some(Self::PackSnorm4x8),
            68 => Some(Self::PackUnorm2x16),
            69 => Some(Self::PackUnorm4x8),
            70 => Some(Self::Pow),
            71 => Some(Self::Radians),
            72 => Some(Self::Reflect),
            73 => Some(Self::Refract),
            74 => Some(Self::RoundEven),
            75 => Some(Self::Round),
            76 => Some(Self::Sample),
            77 => Some(Self::SampleGrad),
            78 => Some(Self::SampleLod),
            79 => Some(Self::Saturate),
            80 => Some(Self::Sign),
            81 => Some(Self::Sinh),
            82 => Some(Self::Sin),
            83 => Some(Self::Smoothstep),
            84 => Some(Self::Sqrt),
            85 => Some(Self::Step),
            86 => Some(Self::StorageBarrier),
            87 => Some(Self::SubgroupAdd),
            88 => Some(Self::SubgroupAll),
            89 => Some(Self::SubgroupAny),
            90 => Some(Self::SubgroupBallot),
            91 => Some(Self::SubgroupBroadcast),
            92 => Some(Self::SubgroupBroadcastFirst),
            93 => Some(Self::SubgroupExclusiveAdd),
            94 => Some(Self::SubgroupInclusiveAdd),
            95 => Some(Self::SubgroupMax),
            96 => Some(Self::SubgroupMin),
            97 => Some(Self::SubgroupShuffle),
            98 => Some(Self::SubpassLoad),
            99 => Some(Self::Tanh),
            100 => Some(Self::Tan),
            101 => Some(Self::TextureHeight),
            102 => Some(Self::TextureRead),
            103 => Some(Self::TextureSize),
            104 => Some(Self::TextureWidth),
            105 => Some(Self::TextureWrite),
            106 => Some(Self::ToLinearSrgb),
            107 => Some(Self::Transpose),
            108 => Some(Self::Trunc),
            109 => Some(Self::UintBitsToFloat),
            110 => Some(Self::UnpackHalf2x16),
            111 => Some(Self::UnpackSnorm2x16),
            112 => Some(Self::UnpackSnorm4x8),
            113 => Some(Self::UnpackUnorm2x16),
            114 => Some(Self::UnpackUnorm4x8),
            115 => Some(Self::WorkgroupBarrier),
            116 => Some(Self::WorkgroupUniformLoad),
            _ => None,
        }
    }
}
