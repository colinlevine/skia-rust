//! Shared C++/Rust ABI types, enum discriminants, and constants for SkSL transform
//! passes and debug tracing. Every discriminant and `#[repr(C)]` struct layout is
//! verified by compile-time `static_assert`s in `SkSLTransform_rust.cpp` and
//! `SkSLTracing_rust.cpp`.

// ============================================================================
// ModifierFlag bitmask constants (matches `SkSL::ModifierFlag`)
// ============================================================================

pub const MODIFIER_NONE: i32 = 0;
pub const MODIFIER_FLAT: i32 = 1 << 0;
pub const MODIFIER_NO_PERSPECTIVE: i32 = 1 << 1;
pub const MODIFIER_CONST: i32 = 1 << 2;
pub const MODIFIER_UNIFORM: i32 = 1 << 3;
pub const MODIFIER_IN: i32 = 1 << 4;
pub const MODIFIER_OUT: i32 = 1 << 5;
pub const MODIFIER_HIGHP: i32 = 1 << 6;
pub const MODIFIER_MEDIUMP: i32 = 1 << 7;
pub const MODIFIER_LOWP: i32 = 1 << 8;
pub const MODIFIER_READ_ONLY: i32 = 1 << 9;
pub const MODIFIER_WRITE_ONLY: i32 = 1 << 10;
pub const MODIFIER_BUFFER: i32 = 1 << 11;
pub const MODIFIER_PIXEL_LOCAL: i32 = 1 << 12;
pub const MODIFIER_WORKGROUP: i32 = 1 << 13;
pub const MODIFIER_EXPORT: i32 = 1 << 14;
pub const MODIFIER_ES3: i32 = 1 << 15;
pub const MODIFIER_PURE: i32 = 1 << 16;
pub const MODIFIER_INLINE: i32 = 1 << 17;
pub const MODIFIER_NO_INLINE: i32 = 1 << 18;

// ============================================================================
// Builtin layout IDs (matches `SkSLCompiler.h`)
// ============================================================================

pub const SK_FRAGCOLOR_BUILTIN: i32 = 10001;
pub const SK_LASTFRAGCOLOR_BUILTIN: i32 = 10008;
pub const SK_SECONDARYFRAGCOLOR_BUILTIN: i32 = 10012;
pub const SK_FRAGCOORD_BUILTIN: i32 = 15;
pub const SK_CLOCKWISE_BUILTIN: i32 = 17;
pub const SK_SUBGROUPSIZE_BUILTIN: i32 = 36;
pub const SK_SUBGROUPID_BUILTIN: i32 = 40;
pub const SK_SUBGROUPINVOCATIONID_BUILTIN: i32 = 41;

// ============================================================================
// IntrinsicKind constants (matches `SkSL::IntrinsicKind`)
// ============================================================================

pub const INTRINSIC_NOT_INTRINSIC: i8 = -1;
pub const INTRINSIC_DFDY: i8 = 23;
pub const INTRINSIC_SUBGROUP_ADD: i8 = 87;
pub const INTRINSIC_SUBGROUP_ALL: i8 = 88;
pub const INTRINSIC_SUBGROUP_ANY: i8 = 89;
pub const INTRINSIC_SUBGROUP_BALLOT: i8 = 90;
pub const INTRINSIC_SUBGROUP_BROADCAST: i8 = 91;
pub const INTRINSIC_SUBGROUP_BROADCAST_FIRST: i8 = 92;
pub const INTRINSIC_SUBGROUP_EXCLUSIVE_ADD: i8 = 93;
pub const INTRINSIC_SUBGROUP_INCLUSIVE_ADD: i8 = 94;
pub const INTRINSIC_SUBGROUP_MAX: i8 = 95;
pub const INTRINSIC_SUBGROUP_MIN: i8 = 96;
pub const INTRINSIC_SUBGROUP_SHUFFLE: i8 = 97;

#[inline]
pub const fn is_subgroup_intrinsic(kind: i8) -> bool {
    matches!(
        kind,
        INTRINSIC_SUBGROUP_ADD
            | INTRINSIC_SUBGROUP_ALL
            | INTRINSIC_SUBGROUP_ANY
            | INTRINSIC_SUBGROUP_BALLOT
            | INTRINSIC_SUBGROUP_BROADCAST
            | INTRINSIC_SUBGROUP_BROADCAST_FIRST
            | INTRINSIC_SUBGROUP_EXCLUSIVE_ADD
            | INTRINSIC_SUBGROUP_INCLUSIVE_ADD
            | INTRINSIC_SUBGROUP_MAX
            | INTRINSIC_SUBGROUP_MIN
            | INTRINSIC_SUBGROUP_SHUFFLE
    )
}

// ============================================================================
// ProgramKind (matches `SkSL::ProgramKind : int8_t`)
// ============================================================================

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    #[inline]
    pub const fn from_i8(v: i8) -> Option<Self> {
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

// ============================================================================
// ProgramElementKind / StatementKind / ExpressionKind (matches `SkSLIRNode.h`)
// ============================================================================

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProgramElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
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

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

// ============================================================================
// VariableStorage, BlockKind, SwizzleComponent, Type::NumberKind
// ============================================================================

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    UnbracedBlock = 0,
    BracedScope = 1,
    CompoundStatement = 2,
}

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwizzleComponent {
    X = 0,
    Y = 1,
    Z = 2,
    W = 3,
}

#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    Float = 0,
    Signed = 1,
    Unsigned = 2,
    Boolean = 3,
    Nonnumeric = 4,
}

impl NumberKind {
    #[inline]
    pub const fn from_i8(v: i8) -> Self {
        match v {
            0 => Self::Float,
            1 => Self::Signed,
            2 => Self::Unsigned,
            3 => Self::Boolean,
            _ => Self::Nonnumeric,
        }
    }
}

// ============================================================================
// ProgramInterface (matches `SkSL::ProgramInterface`)
// ============================================================================

pub const RTFLIP_NONE: u8 = 0b0000_0000;
pub const RTFLIP_FRAG_COORD: u8 = 0b0000_0001;
pub const RTFLIP_CLOCKWISE: u8 = 0b0000_0010;
pub const RTFLIP_DERIVATIVE: u8 = 0b0000_0100;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgramInterface {
    pub rt_flip_uniform: u8,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub use_subgroups: bool,
}

// ============================================================================
// TraceInfo::Op & TraceInfo (matches `SkSL::TraceInfo`)
// ============================================================================

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceOp {
    Line = 0,
    Var = 1,
    Enter = 2,
    Exit = 3,
    Scope = 4,
}

impl TraceOp {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Line),
            1 => Some(Self::Var),
            2 => Some(Self::Enter),
            3 => Some(Self::Exit),
            4 => Some(Self::Scope),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceInfo {
    pub op: i32,
    pub data: [i32; 2],
}

impl TraceInfo {
    #[inline]
    pub const fn new(op: TraceOp, d0: i32, d1: i32) -> Self {
        Self {
            op: op as i32,
            data: [d0, d1],
        }
    }
}
