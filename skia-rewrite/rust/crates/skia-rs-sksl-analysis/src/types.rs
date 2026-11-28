//! Shared SkSL IR & analysis enums, constants, and `#[repr(C)]` POD descriptors.
//!
//! Every discriminant and struct layout here matches the corresponding C++ SkSL
//! definition and is verified at compile time via `static_assert`s in
//! `src/rust_bridge/SkSLAnalysis_rust.cpp` and `SkSLAnalysisPasses_rust.cpp`.

/// `SkSL::kVariableSlotLimit` (from `src/sksl/SkSLDefines.h`).
pub const VARIABLE_SLOT_LIMIT: usize = 100_000;

/// `kProgramStackDepthLimit` (from `src/sksl/analysis/SkSLCheckProgramStructure.cpp`).
pub const PROGRAM_STACK_DEPTH_LIMIT: usize = 50;

/// `kLoopTerminationLimit` (default non-fuzzer value from `SkSLGetLoopUnrollInfo.cpp`).
pub const DEFAULT_LOOP_TERMINATION_LIMIT: i32 = 100_000;

/// `SK_FRAGCOORD_BUILTIN` (from `src/sksl/SkSLCompiler.h`).
pub const SK_FRAGCOORD_BUILTIN: i32 = 15;

/// `Compiler::RTADJUST_NAME` (from `src/sksl/SkSLCompiler.h`).
pub const RTADJUST_NAME: &str = "sk_RTAdjust";

/// `SkSL::Analysis::kUnspecialized` (from `src/sksl/analysis/SkSLSpecialization.h`).
pub const UNSPECIALIZED: i32 = -1;

/// `SkSL::IntrinsicKind` constants referenced by analysis passes.
pub mod intrinsic_kind {
    pub const NOT_INTRINSIC: i8 = -1;
    pub const FROM_LINEAR_SRGB: i8 = 39;
    pub const TO_LINEAR_SRGB: i8 = 106;
}

/// `SkSL::ProgramElementKind` (from `src/sksl/ir/SkSLIRNode.h`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProgramElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

impl ProgramElementKind {
    pub fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Extension),
            1 => Some(Self::Function),
            2 => Some(Self::FunctionPrototype),
            3 => Some(Self::GlobalVar),
            4 => Some(Self::InterfaceBlock),
            5 => Some(Self::Modifiers),
            6 => Some(Self::StructDefinition),
            _ => None,
        }
    }
}

/// `SkSL::StatementKind` (from `src/sksl/ir/SkSLIRNode.h`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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
    pub fn from_raw(v: i32) -> Option<Self> {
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

/// `SkSL::ExpressionKind` (from `src/sksl/ir/SkSLIRNode.h`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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
    pub fn from_raw(v: i32) -> Option<Self> {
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

/// `SkSL::OperatorKind` (from `src/sksl/SkSLOperator.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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
    pub fn from_raw(v: u8) -> Option<Self> {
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

    /// Mirrors `Operator::isAssignment()`.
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
}

/// `SkSL::ProgramKind` (from `src/sksl/SkSLProgramKind.h`).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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
    pub fn from_raw(v: i8) -> Option<Self> {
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

    pub const fn is_compute(self) -> bool {
        matches!(self, Self::Compute)
    }

    pub const fn is_runtime_effect(self) -> bool {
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
}

/// `SkSL::VariableRefKind` (from `src/sksl/ir/SkSLVariableReference.h`).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VariableRefKind {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    Pointer = 3,
}

impl VariableRefKind {
    pub fn from_raw(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Read),
            1 => Some(Self::Write),
            2 => Some(Self::ReadWrite),
            3 => Some(Self::Pointer),
            _ => None,
        }
    }
}

/// `SkSL::VariableStorage` (from `src/sksl/ir/SkSLVariable.h`).
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

impl VariableStorage {
    pub fn from_raw(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Global),
            1 => Some(Self::InterfaceBlock),
            2 => Some(Self::Local),
            3 => Some(Self::Parameter),
            _ => None,
        }
    }
}

/// `SkSL::Analysis::ReturnComplexity` (from `src/sksl/SkSLAnalysis.h`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReturnComplexity {
    SingleSafeReturn = 0,
    ScopedReturns = 1,
    EarlyReturns = 2,
}

/// `SkSL::SampleUsage::Kind` (from `include/private/SkSLSampleUsage.h`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SampleUsageKind {
    None = 0,
    PassThrough = 1,
    UniformMatrix = 2,
    FragCoord = 3,
    Explicit = 4,
}

impl SampleUsageKind {
    pub fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::PassThrough),
            2 => Some(Self::UniformMatrix),
            3 => Some(Self::FragCoord),
            4 => Some(Self::Explicit),
            _ => None,
        }
    }
}

/// `SkSL::ModifierFlag` bitmask constants (from `src/sksl/ir/SkSLModifierFlags.h`).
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

/// `SkSL::LayoutFlag` bitmask constants (from `src/sksl/ir/SkSLLayout.h`).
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

/// Canonical type equality key matching `SkSL::Type::matches()`.
///
/// For non-array types: `resolved_id = &type.resolve()`, `is_array = false`, `array_columns = 0`.
/// For array types: `resolved_id = &type.componentType().resolve()`, `is_array = true`,
/// `array_columns = type.columns()`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TypeKey {
    pub resolved_id: usize,
    pub array_columns: i32,
    pub is_array: bool,
    pub _pad: [u8; 3],
}

/// `SkSL::Analysis::LoopControlFlowInfo` (from `src/sksl/SkSLAnalysis.h`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LoopControlFlowInfo {
    pub has_continue: bool,
    pub has_break: bool,
    pub has_return: bool,
}

/// `SkSL::ProgramUsage::VariableCounts` (from `src/sksl/analysis/SkSLProgramUsage.h`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VariableCounts {
    pub var_exists: i32,
    pub read: i32,
    pub write: i32,
}
