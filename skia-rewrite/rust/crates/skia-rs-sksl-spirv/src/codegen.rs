//! Complete binary SPIR-V 1.3 code generator in `#![forbid(unsafe_code)]` safe Rust.
//!
//! Direct, word-for-word faithful port of `src/sksl/codegen/SkSLSPIRVCodeGenerator.cpp`.

use std::collections::BTreeSet;
use crate::FxHashMap;

use crate::spirv_defs::{
    addressing_model, builtin_id, capability, control_mask, decoration, exec_mode, exec_model,
    glsl_std_450, group_op, image_format, image_operands, memory_model, memory_semantics,
    reserved_id, scope, spv_builtin, spv_dim, spv_op, spv_storage_class, StorageClass,
    SHARPEN_TEXTURES_BIAS, SKSL_MAGIC, SKSL_RTFLIP_NAME, SPIRV_VERSION, SPV_ID_NA,
    SPV_MAGIC_NUMBER,
};
use crate::types::{
    layout_flag, modifier_flag, ExprId, ExprIr, ExprNode, FieldIr, FuncDeclIr, FuncId,
    IntrinsicKind, Layout, MemoryLayout, NumberKind, OperatorKind, Position, ProgramElementIr,
    ProgramIr, ProgramKind, SkiaTHashSetU32, SpirvCaps, SpirvSettings, StmtId, StmtIr, StmtNode,
    TextureAccess, TypeId, TypeIr, TypeKind, VarId, VarIr, VariableStorage, INVALID_ID,
    UNSPECIALIZED,
};

pub type SpvId = u32;
pub type SpirvBlob = Vec<u32>;

/// Output of `generate_spirv`: emitted 32-bit SPIR-V words and any collected diagnostics.
#[derive(Debug, Clone, Default)]
pub struct SpirvOutput {
    pub words: SpirvBlob,
    pub errors: Vec<(Position, String)>,
}

impl SpirvOutput {
    #[inline]
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Top-level entry point matching `SPIRVCodeGenerator::generateCode()`.
pub fn generate_spirv(
    prog: &mut ProgramIr,
    caps: &SpirvCaps,
    settings: &SpirvSettings,
) -> SpirvOutput {
    let mut cg = SpirvGenerator::new(prog, *caps, *settings);
    let words = cg.generate_code();
    SpirvOutput {
        words,
        errors: cg.errors,
    }
}

// ============================================================================
// Internal helper types
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Precision {
    Default,
    Relaxed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntrinsicOpcodeKind {
    GlslStd450,
    Spirv,
    Special,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecialIntrinsic {
    Atan,
    Clamp,
    MatrixCompMult,
    Max,
    Min,
    Mix,
    Mod,
    DFdy,
    Saturate,
    SampledImage,
    SmoothStep,
    Step,
    SubpassLoad,
    Texture,
    TextureGrad,
    TextureLod,
    TextureRead,
    TextureWrite,
    TextureSize,
    TextureWidth,
    TextureHeight,
    AtomicAdd,
    AtomicLoad,
    AtomicMax,
    AtomicMin,
    AtomicStore,
    StorageBarrier,
    WorkgroupBarrier,
    WorkgroupUniformLoad,
    Subgroup,
}

#[derive(Debug, Clone, Copy)]
struct Intrinsic {
    op_kind: IntrinsicOpcodeKind,
    float_op: i32,
    signed_op: i32,
    unsigned_op: i32,
    bool_op: i32,
}

impl Intrinsic {
    const fn all_glsl(op: u32) -> Self {
        let v = op as i32;
        Self {
            op_kind: IntrinsicOpcodeKind::GlslStd450,
            float_op: v,
            signed_op: v,
            unsigned_op: v,
            bool_op: v,
        }
    }

    const fn by_type_glsl(f: u32, s: u32, u: u32) -> Self {
        Self {
            op_kind: IntrinsicOpcodeKind::GlslStd450,
            float_op: f as i32,
            signed_op: s as i32,
            unsigned_op: u as i32,
            bool_op: spv_op::UNDEF as i32,
        }
    }

    const fn all_spirv(op: u32) -> Self {
        let v = op as i32;
        Self {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: v,
            signed_op: v,
            unsigned_op: v,
            bool_op: v,
        }
    }

    const fn bool_spirv(op: u32) -> Self {
        Self {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::UNDEF as i32,
            signed_op: spv_op::UNDEF as i32,
            unsigned_op: spv_op::UNDEF as i32,
            bool_op: op as i32,
        }
    }

    const fn float_spirv(op: u32) -> Self {
        Self {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: op as i32,
            signed_op: spv_op::UNDEF as i32,
            unsigned_op: spv_op::UNDEF as i32,
            bool_op: spv_op::UNDEF as i32,
        }
    }

    const fn special(kind: SpecialIntrinsic) -> Self {
        let v = kind as i32;
        Self {
            op_kind: IntrinsicOpcodeKind::Special,
            float_op: v,
            signed_op: v,
            unsigned_op: v,
            bool_op: v,
        }
    }

    const fn invalid() -> Self {
        Self {
            op_kind: IntrinsicOpcodeKind::Invalid,
            float_op: 0,
            signed_op: 0,
            unsigned_op: 0,
            bool_op: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
enum WordKind {
    None = 0,
    SpvId = 1,
    Number = 2,
    DefaultPrecisionResult = 3,
    RelaxedPrecisionResult = 4,
    UniqueResult = 5,
    KeyedResult = 6,
    ReservedResult = 7,
}

#[derive(Debug, Clone, Copy)]
struct Word {
    value: i32,
    kind: WordKind,
}

impl Word {
    #[inline]
    const fn spv_id(id: SpvId) -> Self {
        Self {
            value: id as i32,
            kind: WordKind::SpvId,
        }
    }

    #[inline]
    const fn number(val: i32) -> Self {
        Self {
            value: val,
            kind: WordKind::Number,
        }
    }

    #[inline]
    const fn result() -> Self {
        Self {
            value: SPV_ID_NA as i32,
            kind: WordKind::DefaultPrecisionResult,
        }
    }

    #[inline]
    const fn relaxed_result() -> Self {
        Self {
            value: SPV_ID_NA as i32,
            kind: WordKind::RelaxedPrecisionResult,
        }
    }

    #[inline]
    const fn unique_result() -> Self {
        Self {
            value: SPV_ID_NA as i32,
            kind: WordKind::UniqueResult,
        }
    }

    #[inline]
    const fn reserved_result(id: SpvId) -> Self {
        Self {
            value: id as i32,
            kind: WordKind::ReservedResult,
        }
    }

    #[inline]
    const fn keyed_result(key: i32) -> Self {
        Self {
            value: key,
            kind: WordKind::KeyedResult,
        }
    }

    #[inline]
    const fn is_result(self) -> bool {
        (self.kind as i32) >= (WordKind::DefaultPrecisionResult as i32)
    }
}

/// Stack-inlined word buffer for cached SPIR-V instructions (avoids heap allocations
/// on the 99.9% of instructions with <= 8 operand words).
#[derive(Debug, Clone)]
enum SmallWords {
    Inline { buf: [i32; 8], len: u8 },
    Heap(Vec<i32>),
}

impl SmallWords {
    #[inline]
    fn as_slice(&self) -> &[i32] {
        match self {
            SmallWords::Inline { buf, len } => &buf[..*len as usize],
            SmallWords::Heap(v) => v.as_slice(),
        }
    }
}

impl std::ops::Deref for SmallWords {
    type Target = [i32];
    #[inline]
    fn deref(&self) -> &[i32] {
        self.as_slice()
    }
}

impl PartialEq for SmallWords {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for SmallWords {}

impl std::hash::Hash for SmallWords {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Instruction {
    op: u32,
    result_kind: i32,
    words: SmallWords,
}

#[derive(Debug, Clone, Copy)]
struct ConditionalOpCounts {
    num_reachable_ops: usize,
    num_store_ops: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StraightLineLabelType {
    BranchlessBlock,
    BranchIsOnPreviousLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchingLabelType {
    BranchIsAbove,
    BranchIsBelow,
}

/// Destination section buffer for SPIR-V word emission.
enum Target<'a> {
    External(&'a mut SpirvBlob),
    Constant,
    Variable,
    Name,
    Decoration,
    GlobalInit,
}

/// LValue abstraction (Pointer vs Vector Swizzle).
#[derive(Debug, Clone)]
enum LValue {
    Pointer {
        pointer: SpvId,
        is_memory_object: bool,
        spv_type: SpvId,
        precision: Precision,
        storage_class: StorageClass,
    },
    Swizzle {
        vec_pointer: SpvId,
        components: Vec<i8>,
        base_type: TypeId,
        swizzle_type: TypeId,
        storage_class: StorageClass,
    },
}

impl LValue {
    fn get_pointer(&self) -> SpvId {
        match self {
            LValue::Pointer { pointer, .. } => *pointer,
            LValue::Swizzle { .. } => SPV_ID_NA,
        }
    }

    fn storage_class(&self) -> StorageClass {
        match self {
            LValue::Pointer { storage_class, .. } => *storage_class,
            LValue::Swizzle { storage_class, .. } => *storage_class,
        }
    }

    fn apply_swizzle(&mut self, new_components: &[i8], new_type: TypeId) -> bool {
        match self {
            LValue::Pointer { .. } => false,
            LValue::Swizzle {
                components,
                swizzle_type,
                ..
            } => {
                let mut updated = Vec::with_capacity(new_components.len());
                for &c in new_components {
                    if c < 0 || (c as usize) >= components.len() {
                        return false;
                    }
                    updated.push(components[c as usize]);
                }
                *components = updated;
                *swizzle_type = new_type;
                true
            }
        }
    }
}

struct TempVar {
    spv_id: SpvId,
    type_id: TypeId,
    lvalue: LValue,
}

// ============================================================================
// Pure helper functions
// ============================================================================

#[inline]
fn is_out(flags: i32) -> bool {
    (flags & modifier_flag::OUT) != 0
}

#[inline]
fn is_in(flags: i32) -> bool {
    if (flags & modifier_flag::IN) != 0 {
        return true;
    }
    (flags & modifier_flag::OUT) == 0
}

#[inline]
fn layout_flags_to_image_format(flags: i32) -> u32 {
    match flags & layout_flag::ALL_PIXEL_FORMATS {
        layout_flag::RGBA8 => image_format::RGBA8,
        layout_flag::RGBA32F => image_format::RGBA32F,
        layout_flag::R32F => image_format::R32F,
        _ => image_format::UNKNOWN,
    }
}

fn is_sampled_texture_type(ty: &TypeIr, layout_flags: i32) -> bool {
    if ty.is_sampler() {
        return true;
    }
    if ty.type_kind == TypeKind::Texture {
        if ty.dimensions == spv_dim::DIM_SUBPASS_DATA {
            return false;
        }
        if ty.texture_access == TextureAccess::Sample {
            return true;
        }
        if ty.is_read_only_texture() {
            return (layout_flags & layout_flag::ALL_PIXEL_FORMATS) == 0;
        }
    }
    false
}

fn get_storage_class_for_global_variable(
    prog: &ProgramIr,
    var_id: VarId,
    fallback: StorageClass,
) -> StorageClass {
    let var = prog.var(var_id);
    let ty = prog.ty(var.type_id);
    if matches!(
        ty.type_kind,
        TypeKind::Sampler | TypeKind::SeparateSampler | TypeKind::Texture
    ) {
        return StorageClass::UniformConstant;
    }
    let flags = var.modifier_flags;
    if (flags & modifier_flag::IN) != 0 {
        return StorageClass::Input;
    }
    if (flags & modifier_flag::OUT) != 0 {
        return StorageClass::Output;
    }
    if (flags & modifier_flag::UNIFORM) != 0 {
        if (var.layout.flags & layout_flag::PUSH_CONSTANT) != 0 {
            return StorageClass::PushConstant;
        }
        return StorageClass::Uniform;
    }
    if (flags & modifier_flag::BUFFER) != 0 {
        return StorageClass::StorageBuffer;
    }
    if (flags & modifier_flag::WORKGROUP) != 0 {
        return StorageClass::Workgroup;
    }
    fallback
}

fn get_intrinsic(ik: IntrinsicKind) -> Intrinsic {
    match ik {
        IntrinsicKind::Round => Intrinsic::all_glsl(glsl_std_450::ROUND),
        IntrinsicKind::RoundEven => Intrinsic::all_glsl(glsl_std_450::ROUND_EVEN),
        IntrinsicKind::Trunc => Intrinsic::all_glsl(glsl_std_450::TRUNC),
        IntrinsicKind::Abs => Intrinsic::by_type_glsl(
            glsl_std_450::F_ABS,
            glsl_std_450::S_ABS,
            glsl_std_450::S_ABS,
        ),
        IntrinsicKind::Sign => Intrinsic::by_type_glsl(
            glsl_std_450::F_SIGN,
            glsl_std_450::S_SIGN,
            glsl_std_450::S_SIGN,
        ),
        IntrinsicKind::Floor => Intrinsic::all_glsl(glsl_std_450::FLOOR),
        IntrinsicKind::Ceil => Intrinsic::all_glsl(glsl_std_450::CEIL),
        IntrinsicKind::Fract => Intrinsic::all_glsl(glsl_std_450::FRACT),
        IntrinsicKind::Radians => Intrinsic::all_glsl(glsl_std_450::RADIANS),
        IntrinsicKind::Degrees => Intrinsic::all_glsl(glsl_std_450::DEGREES),
        IntrinsicKind::Sin => Intrinsic::all_glsl(glsl_std_450::SIN),
        IntrinsicKind::Cos => Intrinsic::all_glsl(glsl_std_450::COS),
        IntrinsicKind::Tan => Intrinsic::all_glsl(glsl_std_450::TAN),
        IntrinsicKind::Asin => Intrinsic::all_glsl(glsl_std_450::ASIN),
        IntrinsicKind::Acos => Intrinsic::all_glsl(glsl_std_450::ACOS),
        IntrinsicKind::Atan => Intrinsic::special(SpecialIntrinsic::Atan),
        IntrinsicKind::Sinh => Intrinsic::all_glsl(glsl_std_450::SINH),
        IntrinsicKind::Cosh => Intrinsic::all_glsl(glsl_std_450::COSH),
        IntrinsicKind::Tanh => Intrinsic::all_glsl(glsl_std_450::TANH),
        IntrinsicKind::Asinh => Intrinsic::all_glsl(glsl_std_450::ASINH),
        IntrinsicKind::Acosh => Intrinsic::all_glsl(glsl_std_450::ACOSH),
        IntrinsicKind::Atanh => Intrinsic::all_glsl(glsl_std_450::ATANH),
        IntrinsicKind::Pow => Intrinsic::all_glsl(glsl_std_450::POW),
        IntrinsicKind::Exp => Intrinsic::all_glsl(glsl_std_450::EXP),
        IntrinsicKind::Log => Intrinsic::all_glsl(glsl_std_450::LOG),
        IntrinsicKind::Exp2 => Intrinsic::all_glsl(glsl_std_450::EXP2),
        IntrinsicKind::Log2 => Intrinsic::all_glsl(glsl_std_450::LOG2),
        IntrinsicKind::Sqrt => Intrinsic::all_glsl(glsl_std_450::SQRT),
        IntrinsicKind::Inverse => Intrinsic::all_glsl(glsl_std_450::MATRIX_INVERSE),
        IntrinsicKind::OuterProduct => Intrinsic::all_spirv(spv_op::OUTER_PRODUCT),
        IntrinsicKind::Transpose => Intrinsic::all_spirv(spv_op::TRANSPOSE),
        IntrinsicKind::Isinf => Intrinsic::all_spirv(spv_op::IS_INF),
        IntrinsicKind::Isnan => Intrinsic::all_spirv(spv_op::IS_NAN),
        IntrinsicKind::Inversesqrt => Intrinsic::all_glsl(glsl_std_450::INVERSE_SQRT),
        IntrinsicKind::Determinant => Intrinsic::all_glsl(glsl_std_450::DETERMINANT),
        IntrinsicKind::MatrixCompMult => Intrinsic::special(SpecialIntrinsic::MatrixCompMult),
        IntrinsicKind::MatrixInverse => Intrinsic::all_glsl(glsl_std_450::MATRIX_INVERSE),
        IntrinsicKind::Mod => Intrinsic::special(SpecialIntrinsic::Mod),
        IntrinsicKind::Modf => Intrinsic::all_glsl(glsl_std_450::MODF),
        IntrinsicKind::Min => Intrinsic::special(SpecialIntrinsic::Min),
        IntrinsicKind::Max => Intrinsic::special(SpecialIntrinsic::Max),
        IntrinsicKind::Clamp => Intrinsic::special(SpecialIntrinsic::Clamp),
        IntrinsicKind::Saturate => Intrinsic::special(SpecialIntrinsic::Saturate),
        IntrinsicKind::Dot => Intrinsic::float_spirv(spv_op::DOT),
        IntrinsicKind::Mix => Intrinsic::special(SpecialIntrinsic::Mix),
        IntrinsicKind::Step => Intrinsic::special(SpecialIntrinsic::Step),
        IntrinsicKind::Smoothstep => Intrinsic::special(SpecialIntrinsic::SmoothStep),
        IntrinsicKind::Fma => Intrinsic::all_glsl(glsl_std_450::FMA),
        IntrinsicKind::Frexp => Intrinsic::all_glsl(glsl_std_450::FREXP),
        IntrinsicKind::Ldexp => Intrinsic::all_glsl(glsl_std_450::LDEXP),
        IntrinsicKind::PackSnorm4x8 => Intrinsic::all_glsl(glsl_std_450::PACK_SNORM_4X8),
        IntrinsicKind::UnpackSnorm4x8 => Intrinsic::all_glsl(glsl_std_450::UNPACK_SNORM_4X8),
        IntrinsicKind::PackUnorm4x8 => Intrinsic::all_glsl(glsl_std_450::PACK_UNORM_4X8),
        IntrinsicKind::UnpackUnorm4x8 => Intrinsic::all_glsl(glsl_std_450::UNPACK_UNORM_4X8),
        IntrinsicKind::PackSnorm2x16 => Intrinsic::all_glsl(glsl_std_450::PACK_SNORM_2X16),
        IntrinsicKind::UnpackSnorm2x16 => Intrinsic::all_glsl(glsl_std_450::UNPACK_SNORM_2X16),
        IntrinsicKind::PackUnorm2x16 => Intrinsic::all_glsl(glsl_std_450::PACK_UNORM_2X16),
        IntrinsicKind::UnpackUnorm2x16 => Intrinsic::all_glsl(glsl_std_450::UNPACK_UNORM_2X16),
        IntrinsicKind::PackHalf2x16 => Intrinsic::all_glsl(glsl_std_450::PACK_HALF_2X16),
        IntrinsicKind::UnpackHalf2x16 => Intrinsic::all_glsl(glsl_std_450::UNPACK_HALF_2X16),
        IntrinsicKind::Length => Intrinsic::all_glsl(glsl_std_450::LENGTH),
        IntrinsicKind::Distance => Intrinsic::all_glsl(glsl_std_450::DISTANCE),
        IntrinsicKind::Cross => Intrinsic::all_glsl(glsl_std_450::CROSS),
        IntrinsicKind::Normalize => Intrinsic::all_glsl(glsl_std_450::NORMALIZE),
        IntrinsicKind::Faceforward => Intrinsic::all_glsl(glsl_std_450::FACE_FORWARD),
        IntrinsicKind::Reflect => Intrinsic::all_glsl(glsl_std_450::REFLECT),
        IntrinsicKind::Refract => Intrinsic::all_glsl(glsl_std_450::REFRACT),
        IntrinsicKind::BitCount => Intrinsic::all_spirv(spv_op::BIT_COUNT),
        IntrinsicKind::FindLSB => Intrinsic::all_glsl(glsl_std_450::FIND_I_LSB),
        IntrinsicKind::FindMSB => Intrinsic::by_type_glsl(
            glsl_std_450::FIND_S_MSB,
            glsl_std_450::FIND_S_MSB,
            glsl_std_450::FIND_U_MSB,
        ),
        IntrinsicKind::DFdx => Intrinsic::float_spirv(spv_op::D_PDX),
        IntrinsicKind::DFdy => Intrinsic::special(SpecialIntrinsic::DFdy),
        IntrinsicKind::Fwidth => Intrinsic::float_spirv(spv_op::FWIDTH),
        IntrinsicKind::Sample => Intrinsic::special(SpecialIntrinsic::Texture),
        IntrinsicKind::SampleGrad => Intrinsic::special(SpecialIntrinsic::TextureGrad),
        IntrinsicKind::SampleLod => Intrinsic::special(SpecialIntrinsic::TextureLod),
        IntrinsicKind::SubpassLoad => Intrinsic::special(SpecialIntrinsic::SubpassLoad),
        IntrinsicKind::TextureRead => Intrinsic::special(SpecialIntrinsic::TextureRead),
        IntrinsicKind::TextureWrite => Intrinsic::special(SpecialIntrinsic::TextureWrite),
        IntrinsicKind::TextureSize => Intrinsic::special(SpecialIntrinsic::TextureSize),
        IntrinsicKind::TextureWidth => Intrinsic::special(SpecialIntrinsic::TextureWidth),
        IntrinsicKind::TextureHeight => Intrinsic::special(SpecialIntrinsic::TextureHeight),
        IntrinsicKind::FloatBitsToInt
        | IntrinsicKind::FloatBitsToUint
        | IntrinsicKind::IntBitsToFloat
        | IntrinsicKind::UintBitsToFloat => Intrinsic::all_spirv(spv_op::BITCAST),
        IntrinsicKind::Any => Intrinsic::bool_spirv(spv_op::ANY),
        IntrinsicKind::All => Intrinsic::bool_spirv(spv_op::ALL),
        IntrinsicKind::Not => Intrinsic::bool_spirv(spv_op::LOGICAL_NOT),
        IntrinsicKind::Equal => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_ORD_EQUAL as i32,
            signed_op: spv_op::I_EQUAL as i32,
            unsigned_op: spv_op::I_EQUAL as i32,
            bool_op: spv_op::LOGICAL_EQUAL as i32,
        },
        IntrinsicKind::NotEqual => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_UNORD_NOT_EQUAL as i32,
            signed_op: spv_op::I_NOT_EQUAL as i32,
            unsigned_op: spv_op::I_NOT_EQUAL as i32,
            bool_op: spv_op::LOGICAL_NOT_EQUAL as i32,
        },
        IntrinsicKind::LessThan => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_ORD_LESS_THAN as i32,
            signed_op: spv_op::S_LESS_THAN as i32,
            unsigned_op: spv_op::U_LESS_THAN as i32,
            bool_op: spv_op::UNDEF as i32,
        },
        IntrinsicKind::LessThanEqual => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_ORD_LESS_THAN_EQUAL as i32,
            signed_op: spv_op::S_LESS_THAN_EQUAL as i32,
            unsigned_op: spv_op::U_LESS_THAN_EQUAL as i32,
            bool_op: spv_op::UNDEF as i32,
        },
        IntrinsicKind::GreaterThan => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_ORD_GREATER_THAN as i32,
            signed_op: spv_op::S_GREATER_THAN as i32,
            unsigned_op: spv_op::U_GREATER_THAN as i32,
            bool_op: spv_op::UNDEF as i32,
        },
        IntrinsicKind::GreaterThanEqual => Intrinsic {
            op_kind: IntrinsicOpcodeKind::Spirv,
            float_op: spv_op::F_ORD_GREATER_THAN_EQUAL as i32,
            signed_op: spv_op::S_GREATER_THAN_EQUAL as i32,
            unsigned_op: spv_op::U_GREATER_THAN_EQUAL as i32,
            bool_op: spv_op::UNDEF as i32,
        },
        IntrinsicKind::AtomicAdd => Intrinsic::special(SpecialIntrinsic::AtomicAdd),
        IntrinsicKind::AtomicLoad => Intrinsic::special(SpecialIntrinsic::AtomicLoad),
        IntrinsicKind::AtomicMax => Intrinsic::special(SpecialIntrinsic::AtomicMax),
        IntrinsicKind::AtomicMin => Intrinsic::special(SpecialIntrinsic::AtomicMin),
        IntrinsicKind::AtomicStore => Intrinsic::special(SpecialIntrinsic::AtomicStore),
        IntrinsicKind::StorageBarrier => Intrinsic::special(SpecialIntrinsic::StorageBarrier),
        IntrinsicKind::WorkgroupBarrier => Intrinsic::special(SpecialIntrinsic::WorkgroupBarrier),
        IntrinsicKind::WorkgroupUniformLoad => {
            Intrinsic::special(SpecialIntrinsic::WorkgroupUniformLoad)
        }
        IntrinsicKind::SubgroupAdd
        | IntrinsicKind::SubgroupAll
        | IntrinsicKind::SubgroupAny
        | IntrinsicKind::SubgroupBallot
        | IntrinsicKind::SubgroupBroadcast
        | IntrinsicKind::SubgroupBroadcastFirst
        | IntrinsicKind::SubgroupExclusiveAdd
        | IntrinsicKind::SubgroupInclusiveAdd
        | IntrinsicKind::SubgroupMax
        | IntrinsicKind::SubgroupMin
        | IntrinsicKind::SubgroupShuffle => Intrinsic::special(SpecialIntrinsic::Subgroup),
        _ => Intrinsic::invalid(),
    }
}

fn special_from_i32(v: i32) -> SpecialIntrinsic {
    match v {
        x if x == SpecialIntrinsic::Atan as i32 => SpecialIntrinsic::Atan,
        x if x == SpecialIntrinsic::Clamp as i32 => SpecialIntrinsic::Clamp,
        x if x == SpecialIntrinsic::MatrixCompMult as i32 => SpecialIntrinsic::MatrixCompMult,
        x if x == SpecialIntrinsic::Max as i32 => SpecialIntrinsic::Max,
        x if x == SpecialIntrinsic::Min as i32 => SpecialIntrinsic::Min,
        x if x == SpecialIntrinsic::Mix as i32 => SpecialIntrinsic::Mix,
        x if x == SpecialIntrinsic::Mod as i32 => SpecialIntrinsic::Mod,
        x if x == SpecialIntrinsic::DFdy as i32 => SpecialIntrinsic::DFdy,
        x if x == SpecialIntrinsic::Saturate as i32 => SpecialIntrinsic::Saturate,
        x if x == SpecialIntrinsic::SampledImage as i32 => SpecialIntrinsic::SampledImage,
        x if x == SpecialIntrinsic::SmoothStep as i32 => SpecialIntrinsic::SmoothStep,
        x if x == SpecialIntrinsic::Step as i32 => SpecialIntrinsic::Step,
        x if x == SpecialIntrinsic::SubpassLoad as i32 => SpecialIntrinsic::SubpassLoad,
        x if x == SpecialIntrinsic::Texture as i32 => SpecialIntrinsic::Texture,
        x if x == SpecialIntrinsic::TextureGrad as i32 => SpecialIntrinsic::TextureGrad,
        x if x == SpecialIntrinsic::TextureLod as i32 => SpecialIntrinsic::TextureLod,
        x if x == SpecialIntrinsic::TextureRead as i32 => SpecialIntrinsic::TextureRead,
        x if x == SpecialIntrinsic::TextureWrite as i32 => SpecialIntrinsic::TextureWrite,
        x if x == SpecialIntrinsic::TextureSize as i32 => SpecialIntrinsic::TextureSize,
        x if x == SpecialIntrinsic::TextureWidth as i32 => SpecialIntrinsic::TextureWidth,
        x if x == SpecialIntrinsic::TextureHeight as i32 => SpecialIntrinsic::TextureHeight,
        x if x == SpecialIntrinsic::AtomicAdd as i32 => SpecialIntrinsic::AtomicAdd,
        x if x == SpecialIntrinsic::AtomicLoad as i32 => SpecialIntrinsic::AtomicLoad,
        x if x == SpecialIntrinsic::AtomicMax as i32 => SpecialIntrinsic::AtomicMax,
        x if x == SpecialIntrinsic::AtomicMin as i32 => SpecialIntrinsic::AtomicMin,
        x if x == SpecialIntrinsic::AtomicStore as i32 => SpecialIntrinsic::AtomicStore,
        x if x == SpecialIntrinsic::StorageBarrier as i32 => SpecialIntrinsic::StorageBarrier,
        x if x == SpecialIntrinsic::WorkgroupBarrier as i32 => SpecialIntrinsic::WorkgroupBarrier,
        x if x == SpecialIntrinsic::WorkgroupUniformLoad as i32 => {
            SpecialIntrinsic::WorkgroupUniformLoad
        }
        _ => SpecialIntrinsic::Subgroup,
    }
}

// ============================================================================
// SpirvGenerator
// ============================================================================

struct SpirvGenerator<'p> {
    prog: &'p mut ProgramIr,
    caps: SpirvCaps,
    settings: SpirvSettings,

    capabilities: SkiaTHashSetU32,
    id_count: SpvId,
    glsl_extended_instructions: SpvId,

    function_map: FxHashMap<(FuncId, i32), SpvId>,
    active_specialization_index: i32,
    active_specialization: Option<FxHashMap<VarId, ExprId>>,

    variable_map: FxHashMap<VarId, SpvId>,
    struct_map: FxHashMap<TypeId, SpvId>,

    global_initializers_buffer: SpirvBlob,
    constant_buffer: SpirvBlob,
    variable_buffer: SpirvBlob,
    name_buffer: SpirvBlob,
    decoration_buffer: SpirvBlob,

    use_texture_sampler_pairs: bool,
    synthesized_sampler_map: FxHashMap<VarId, (VarId, VarId)>,

    op_cache: FxHashMap<Instruction, SpvId>,
    spv_id_cache: FxHashMap<SpvId, Instruction>,
    store_cache: FxHashMap<SpvId, SpvId>,
    reachable_ops: Vec<SpvId>,
    store_ops: Vec<SpvId>,

    current_block: SpvId,
    break_target: Vec<SpvId>,
    continue_target: Vec<SpvId>,
    wrote_rt_flip: bool,
    rt_flip_field: Option<(VarId, i32)>,
    device_fragcoords_var: Option<VarId>,
    device_clockwise_var: Option<VarId>,

    top_level_uniforms: Vec<VarId>,
    top_level_uniform_map: FxHashMap<VarId, i32>,
    uniform_buffer_id: SpvId,

    errors: Vec<(Position, String)>,
}

impl<'p> SpirvGenerator<'p> {
    fn new(prog: &'p mut ProgramIr, caps: SpirvCaps, settings: SpirvSettings) -> Self {
        Self {
            prog,
            caps,
            settings,
            capabilities: SkiaTHashSetU32::default(),
            id_count: reserved_id::FIRST_UNRESERVED,
            glsl_extended_instructions: 0,
            function_map: FxHashMap::default(),
            active_specialization_index: UNSPECIALIZED,
            active_specialization: None,
            variable_map: FxHashMap::default(),
            struct_map: FxHashMap::default(),
            global_initializers_buffer: Vec::with_capacity(16),
            constant_buffer: Vec::with_capacity(256),
            variable_buffer: Vec::with_capacity(32),
            name_buffer: Vec::with_capacity(128),
            decoration_buffer: Vec::with_capacity(256),
            use_texture_sampler_pairs: false,
            synthesized_sampler_map: FxHashMap::default(),
            op_cache: FxHashMap::default(),
            spv_id_cache: FxHashMap::default(),
            store_cache: FxHashMap::default(),
            reachable_ops: Vec::new(),
            store_ops: Vec::new(),
            current_block: 0,
            break_target: Vec::new(),
            continue_target: Vec::new(),
            wrote_rt_flip: false,
            rt_flip_field: None,
            device_fragcoords_var: None,
            device_clockwise_var: None,
            top_level_uniforms: Vec::new(),
            top_level_uniform_map: FxHashMap::default(),
            uniform_buffer_id: SPV_ID_NA,
            errors: Vec::new(),
        }
    }

    #[inline]
    fn error(&mut self, pos: Position, msg: String) {
        self.errors.push((pos, msg));
    }

    #[inline]
    fn add_capability(&mut self, cap: u32) {
        self.capabilities.add(cap);
    }

    #[inline]
    fn is_float(&self, type_id: TypeId) -> bool {
        let t = self.prog.ty(type_id);
        (t.is_scalar() || t.is_vector() || t.is_matrix())
            && self.prog.ty(self.prog.component_type_id(type_id)).is_float()
    }

    #[inline]
    fn is_signed(&self, type_id: TypeId) -> bool {
        let t = self.prog.ty(type_id);
        (t.is_scalar() || t.is_vector())
            && self
                .prog
                .ty(self.prog.component_type_id(type_id))
                .is_signed()
    }

    #[inline]
    fn is_unsigned(&self, type_id: TypeId) -> bool {
        let t = self.prog.ty(type_id);
        (t.is_scalar() || t.is_vector())
            && self
                .prog
                .ty(self.prog.component_type_id(type_id))
                .is_unsigned()
    }

    #[inline]
    fn is_bool(&self, type_id: TypeId) -> bool {
        let t = self.prog.ty(type_id);
        (t.is_scalar() || t.is_vector())
            && self
                .prog
                .ty(self.prog.component_type_id(type_id))
                .is_boolean()
    }

    #[inline]
    fn pick_by_type<T: Copy>(&self, type_id: TypeId, if_f: T, if_s: T, if_u: T, if_b: T) -> T {
        if self.is_float(type_id) {
            if_f
        } else if self.is_signed(type_id) {
            if_s
        } else if self.is_unsigned(type_id) {
            if_u
        } else if self.is_bool(type_id) {
            if_b
        } else {
            if_f
        }
    }

    #[inline]
    fn types_match(&self, a: TypeId, b: TypeId) -> bool {
        if self.prog.types_match_exact(a, b) {
            return true;
        }
        let ta = self.prog.ty(a);
        let tb = self.prog.ty(b);
        ta.type_kind == tb.type_kind
            && (ta.is_scalar() || ta.is_vector() || ta.is_matrix())
            && ta.columns == tb.columns
            && ta.rows == tb.rows
            && self.prog.ty(self.prog.component_type_id(a)).number_kind
                == self.prog.ty(self.prog.component_type_id(b)).number_kind
    }

    #[inline]
    fn word_result_for_type(&self, type_id: TypeId) -> Word {
        if self.prog.has_precision(type_id) && !self.prog.ty(type_id).high_precision() {
            Word::relaxed_result()
        } else {
            Word::result()
        }
    }

    #[inline]
    fn next_id_for_type(&mut self, type_id: Option<TypeId>) -> SpvId {
        let prec = match type_id {
            Some(tid)
                if self.prog.has_precision(tid) && !self.prog.ty(tid).high_precision() =>
            {
                Precision::Relaxed
            }
            _ => Precision::Default,
        };
        self.next_id(prec)
    }

    #[inline]
    fn next_id(&mut self, precision: Precision) -> SpvId {
        if precision == Precision::Relaxed && !self.settings.force_high_precision {
            let id = self.id_count;
            self.write_inst_2(
                spv_op::DECORATE,
                id as i32,
                decoration::RELAXED_PRECISION as i32,
                &mut Target::Decoration,
            );
        }
        let id = self.id_count;
        self.id_count += 1;
        id
    }

    // ========================================================================
    // Low-level word / instruction emitters
    // ========================================================================

    #[inline]
    fn push_word(&mut self, word: i32, target: &mut Target<'_>) {
        let w = word as u32;
        match target {
            Target::External(b) => b.push(w),
            Target::Constant => self.constant_buffer.push(w),
            Target::Variable => self.variable_buffer.push(w),
            Target::Name => self.name_buffer.push(w),
            Target::Decoration => self.decoration_buffer.push(w),
            Target::GlobalInit => self.global_initializers_buffer.push(w),
        }
    }

    fn write_op_code(&mut self, op_code: u32, length: i32, target: &mut Target<'_>) {
        let mut found_dead_code = false;
        if spv_op::is_control_flow(op_code) {
            found_dead_code = self.current_block == 0;
            self.current_block = 0;
        } else if !spv_op::is_globally_reachable(op_code) {
            found_dead_code = self.current_block == 0;
        }

        if found_dead_code {
            let lbl = self.next_id(Precision::Default);
            self.write_label_straight(lbl, StraightLineLabelType::BranchlessBlock, target);
        }

        self.push_word(((length as u32) << 16 | op_code) as i32, target);
    }

    fn write_string(&mut self, s: &str, target: &mut Target<'_>) {
        let bytes = s.as_bytes();
        let word_count = bytes.len() / 4 + 1;
        for chunk_idx in 0..word_count {
            let mut buf = [0u8; 4];
            let start = chunk_idx * 4;
            if start < bytes.len() {
                let end = (start + 4).min(bytes.len());
                buf[..(end - start)].copy_from_slice(&bytes[start..end]);
            }
            self.push_word(u32::from_le_bytes(buf) as i32, target);
        }
    }

    #[inline]
    fn write_inst_0(&mut self, op: u32, target: &mut Target<'_>) {
        self.write_op_code(op, 1, target);
    }

    #[inline]
    fn write_inst_1(&mut self, op: u32, w1: i32, target: &mut Target<'_>) {
        self.write_op_code(op, 2, target);
        self.push_word(w1, target);
    }

    #[inline]
    fn write_inst_str(&mut self, op: u32, s: &str, target: &mut Target<'_>) {
        self.write_op_code(op, 1 + (s.len() + 4) as i32 / 4, target);
        self.write_string(s, target);
    }

    #[inline]
    fn write_inst_1_str(&mut self, op: u32, w1: i32, s: &str, target: &mut Target<'_>) {
        self.write_op_code(op, 2 + (s.len() + 4) as i32 / 4, target);
        self.push_word(w1, target);
        self.write_string(s, target);
    }

    #[inline]
    fn write_inst_2_str(&mut self, op: u32, w1: i32, w2: i32, s: &str, target: &mut Target<'_>) {
        self.write_op_code(op, 3 + (s.len() + 4) as i32 / 4, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.write_string(s, target);
    }

    #[inline]
    fn write_inst_2(&mut self, op: u32, w1: i32, w2: i32, target: &mut Target<'_>) {
        self.write_op_code(op, 3, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
    }

    #[inline]
    fn write_inst_3(&mut self, op: u32, w1: i32, w2: i32, w3: i32, target: &mut Target<'_>) {
        self.write_op_code(op, 4, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.push_word(w3, target);
    }

    #[inline]
    fn write_inst_4(
        &mut self,
        op: u32,
        w1: i32,
        w2: i32,
        w3: i32,
        w4: i32,
        target: &mut Target<'_>,
    ) {
        self.write_op_code(op, 5, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.push_word(w3, target);
        self.push_word(w4, target);
    }

    #[inline]
    fn write_inst_5(
        &mut self,
        op: u32,
        w1: i32,
        w2: i32,
        w3: i32,
        w4: i32,
        w5: i32,
        target: &mut Target<'_>,
    ) {
        self.write_op_code(op, 6, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.push_word(w3, target);
        self.push_word(w4, target);
        self.push_word(w5, target);
    }

    #[inline]
    fn write_inst_6(
        &mut self,
        op: u32,
        w1: i32,
        w2: i32,
        w3: i32,
        w4: i32,
        w5: i32,
        w6: i32,
        target: &mut Target<'_>,
    ) {
        self.write_op_code(op, 7, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.push_word(w3, target);
        self.push_word(w4, target);
        self.push_word(w5, target);
        self.push_word(w6, target);
    }

    #[inline]
    fn write_inst_7(
        &mut self,
        op: u32,
        w1: i32,
        w2: i32,
        w3: i32,
        w4: i32,
        w5: i32,
        w6: i32,
        w7: i32,
        target: &mut Target<'_>,
    ) {
        self.write_op_code(op, 8, target);
        self.push_word(w1, target);
        self.push_word(w2, target);
        self.push_word(w3, target);
        self.push_word(w4, target);
        self.push_word(w5, target);
        self.push_word(w6, target);
        self.push_word(w7, target);
    }

    #[inline]
    fn build_instruction_key(op_code: u32, words: &[Word]) -> (Instruction, SpvId) {
        let mut result_kind = WordKind::None as i32;
        let mut predefined_result_id = SPV_ID_NA;
        let key_words = if words.len() <= 8 {
            let mut buf = [0i32; 8];
            for (i, w) in words.iter().enumerate() {
                buf[i] = w.value;
                if w.is_result() {
                    result_kind = w.kind as i32;
                    predefined_result_id = w.value as SpvId;
                }
            }
            SmallWords::Inline {
                buf,
                len: words.len() as u8,
            }
        } else {
            let mut vec = Vec::with_capacity(words.len());
            for w in words {
                vec.push(w.value);
                if w.is_result() {
                    result_kind = w.kind as i32;
                    predefined_result_id = w.value as SpvId;
                }
            }
            SmallWords::Heap(vec)
        };
        (
            Instruction {
                op: op_code,
                result_kind,
                words: key_words,
            },
            predefined_result_id,
        )
    }

    fn write_cached_instruction(
        &mut self,
        op_code: u32,
        words: &[Word],
        target: &mut Target<'_>,
    ) -> SpvId {
        let (key, predefined_result_id) = Self::build_instruction_key(op_code, words);
        if let Some(&cached) = self.op_cache.get(&key) {
            return cached;
        }

        let mut result = SPV_ID_NA;
        let mut precision = Precision::Default;

        match key.result_kind {
            k if k == WordKind::UniqueResult as i32 => {
                result = self.next_id(Precision::Default);
                self.spv_id_cache.insert(result, key);
            }
            k if k == WordKind::None as i32 => {
                self.op_cache.insert(key, result);
            }
            k if k == WordKind::RelaxedPrecisionResult as i32
                || k == WordKind::KeyedResult as i32
                || k == WordKind::DefaultPrecisionResult as i32 =>
            {
                if k == WordKind::RelaxedPrecisionResult as i32 {
                    precision = Precision::Relaxed;
                }
                result = self.next_id(precision);
                self.op_cache.insert(key.clone(), result);
                self.spv_id_cache.insert(result, key);
                if !spv_op::is_globally_reachable(op_code) {
                    self.reachable_ops.push(result);
                }
            }
            k if k == WordKind::ReservedResult as i32 => {
                result = predefined_result_id;
                self.op_cache.insert(key.clone(), result);
                self.spv_id_cache.insert(result, key);
            }
            _ => {}
        }

        self.write_op_code(op_code, words.len() as i32 + 1, target);
        for w in words {
            if w.is_result() {
                self.push_word(result as i32, target);
            } else {
                self.push_word(w.value, target);
            }
        }
        result
    }

    fn write_label_straight(
        &mut self,
        label: SpvId,
        _kind: StraightLineLabelType,
        target: &mut Target<'_>,
    ) {
        self.current_block = label;
        self.write_inst_1(spv_op::LABEL, label as i32, target);
    }

    fn write_label_branching(
        &mut self,
        label: SpvId,
        kind: BranchingLabelType,
        ops: ConditionalOpCounts,
        target: &mut Target<'_>,
    ) {
        match kind {
            BranchingLabelType::BranchIsBelow => {
                self.store_cache.clear();
                self.prune_conditional_ops(ops);
            }
            BranchingLabelType::BranchIsAbove => {
                self.prune_conditional_ops(ops);
            }
        }
        self.write_label_straight(label, StraightLineLabelType::BranchlessBlock, target);
    }

    #[inline]
    fn get_conditional_op_counts(&self) -> ConditionalOpCounts {
        ConditionalOpCounts {
            num_reachable_ops: self.reachable_ops.len(),
            num_store_ops: self.store_ops.len(),
        }
    }

    fn prune_conditional_ops(&mut self, ops: ConditionalOpCounts) {
        while self.reachable_ops.len() > ops.num_reachable_ops {
            let prunable = self.reachable_ops.pop().unwrap();
            if let Some(instr) = self.spv_id_cache.remove(&prunable) {
                self.op_cache.remove(&instr);
            }
        }
        while self.store_ops.len() > ops.num_store_ops {
            let ptr = self.store_ops.pop().unwrap();
            self.store_cache.remove(&ptr);
        }
    }

    // ========================================================================
    // Load / Store / Constant / Composite helpers
    // ========================================================================

    fn write_op_load(
        &mut self,
        spv_type: SpvId,
        precision: Precision,
        pointer: SpvId,
        target: &mut Target<'_>,
    ) -> SpvId {
        if let Some(&cached) = self.store_cache.get(&pointer) {
            return cached;
        }
        let result = self.next_id(precision);
        self.write_inst_3(
            spv_op::LOAD,
            spv_type as i32,
            result as i32,
            pointer as i32,
            target,
        );
        result
    }

    fn write_op_store(
        &mut self,
        storage_class: StorageClass,
        pointer: SpvId,
        value: SpvId,
        target: &mut Target<'_>,
    ) {
        self.write_inst_2(spv_op::STORE, pointer as i32, value as i32, target);
        if storage_class == StorageClass::Function {
            self.store_cache.insert(pointer, value);
            self.store_ops.push(pointer);
        }
    }

    fn write_op_constant_true(&mut self, type_id: TypeId) -> SpvId {
        let tid = self.get_type_default(type_id);
        self.write_cached_instruction(
            spv_op::CONSTANT_TRUE,
            &[Word::spv_id(tid), Word::result()],
            &mut Target::Constant,
        )
    }

    fn write_op_constant_false(&mut self, type_id: TypeId) -> SpvId {
        let tid = self.get_type_default(type_id);
        self.write_cached_instruction(
            spv_op::CONSTANT_FALSE,
            &[Word::spv_id(tid), Word::result()],
            &mut Target::Constant,
        )
    }

    fn write_op_constant(&mut self, type_id: TypeId, value_bits: i32) -> SpvId {
        let tid = self.get_type_default(type_id);
        self.write_cached_instruction(
            spv_op::CONSTANT,
            &[Word::spv_id(tid), Word::result(), Word::number(value_bits)],
            &mut Target::Constant,
        )
    }

    fn write_op_constant_composite(&mut self, type_id: TypeId, values: &[SpvId]) -> SpvId {
        let tid = self.get_type_default(type_id);
        let mut words = Vec::with_capacity(2 + values.len());
        words.push(Word::spv_id(tid));
        words.push(Word::result());
        for &v in values {
            words.push(Word::spv_id(v));
        }
        self.write_cached_instruction(spv_op::CONSTANT_COMPOSITE, &words, &mut Target::Constant)
    }

    fn to_constants_one(&self, value: SpvId, out: &mut Vec<SpvId>) -> bool {
        let Some(instr) = self.spv_id_cache.get(&value) else {
            return false;
        };
        match instr.op {
            spv_op::CONSTANT | spv_op::CONSTANT_TRUE | spv_op::CONSTANT_FALSE => {
                out.push(value);
                true
            }
            spv_op::CONSTANT_COMPOSITE => {
                for &w in &instr.words[2..] {
                    if !self.to_constants_one(w as SpvId, out) {
                        return false;
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn to_constants(&self, values: &[SpvId], out: &mut Vec<SpvId>) -> bool {
        for &v in values {
            if !self.to_constants_one(v, out) {
                return false;
            }
        }
        true
    }

    fn write_op_composite_construct(
        &mut self,
        type_id: TypeId,
        values: &[SpvId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let ty_is_vec = self.prog.ty(type_id).is_vector();
        let ty_is_mat = self.prog.ty(type_id).is_matrix();
        if ty_is_vec {
            let mut constants = Vec::with_capacity(4);
            if self.to_constants(values, &mut constants) {
                return self.write_op_constant_composite(type_id, &constants);
            }
        }
        if ty_is_mat {
            let mut constants = Vec::with_capacity(16);
            if self.to_constants(values, &mut constants) {
                let cols = self.prog.ty(type_id).columns as usize;
                let rows = self.prog.ty(type_id).rows as usize;
                let vec_type = self.prog.column_type(type_id);
                let mut column_ids = Vec::with_capacity(cols);
                for index in 0..cols {
                    let slice = &constants[index * rows..(index + 1) * rows];
                    column_ids.push(self.write_op_constant_composite(vec_type, slice));
                }
                return self.write_op_constant_composite(type_id, &column_ids);
            }
        }
        let tid = self.get_type_default(type_id);
        let res = self.word_result_for_type(type_id);
        let mut words = Vec::with_capacity(2 + values.len());
        words.push(Word::spv_id(tid));
        words.push(res);
        for &v in values {
            words.push(Word::spv_id(v));
        }
        self.write_cached_instruction(spv_op::COMPOSITE_CONSTRUCT, &words, target)
    }

    fn result_type_for_instruction(&self, instr: &Instruction) -> Option<&Instruction> {
        let result_type_word = match instr.op {
            spv_op::CONSTANT
            | spv_op::CONSTANT_TRUE
            | spv_op::CONSTANT_FALSE
            | spv_op::CONSTANT_COMPOSITE
            | spv_op::COMPOSITE_CONSTRUCT
            | spv_op::COMPOSITE_EXTRACT
            | spv_op::LOAD => 0,
            _ => return None,
        };
        self.spv_id_cache.get(&(instr.words[result_type_word] as SpvId))
    }

    fn num_components_for_vec_instruction(&self, instr: &Instruction) -> i32 {
        let Some(type_instr) = self.result_type_for_instruction(instr) else {
            return 1;
        };
        if type_instr.op == spv_op::TYPE_VECTOR {
            type_instr.words[2]
        } else {
            1
        }
    }

    fn to_component(&self, id: SpvId, mut component: i32) -> SpvId {
        let Some(instr) = self.spv_id_cache.get(&id) else {
            return SPV_ID_NA;
        };
        if instr.op == spv_op::CONSTANT_COMPOSITE {
            return instr.words[(2 + component) as usize] as SpvId;
        }
        if instr.op == spv_op::COMPOSITE_CONSTRUCT {
            let Some(composed_type) = self.spv_id_cache.get(&(instr.words[0] as SpvId)) else {
                return SPV_ID_NA;
            };
            if composed_type.op != spv_op::TYPE_VECTOR {
                return instr.words[(2 + component) as usize] as SpvId;
            }
            for &current_word in &instr.words[2..] {
                let Some(subinstr) = self.spv_id_cache.get(&(current_word as SpvId)) else {
                    return SPV_ID_NA;
                };
                let num_components = self.num_components_for_vec_instruction(subinstr);
                if component < num_components {
                    if num_components == 1 {
                        return current_word as SpvId;
                    } else {
                        return self.to_component(current_word as SpvId, component);
                    }
                }
                component -= num_components;
            }
            return SPV_ID_NA;
        }
        SPV_ID_NA
    }

    fn write_op_composite_extract(
        &mut self,
        type_id: TypeId,
        base: SpvId,
        component: i32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let result = self.to_component(base, component);
        if result != SPV_ID_NA {
            return result;
        }
        let tid = self.get_type_default(type_id);
        let res = self.word_result_for_type(type_id);
        self.write_cached_instruction(
            spv_op::COMPOSITE_EXTRACT,
            &[
                Word::spv_id(tid),
                res,
                Word::spv_id(base),
                Word::number(component),
            ],
            target,
        )
    }

    fn write_op_composite_extract_2(
        &mut self,
        type_id: TypeId,
        base: SpvId,
        component_a: i32,
        component_b: i32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let result = self.to_component(base, component_a);
        if result != SPV_ID_NA {
            return self.write_op_composite_extract(type_id, result, component_b, target);
        }
        let tid = self.get_type_default(type_id);
        let res = self.word_result_for_type(type_id);
        self.write_cached_instruction(
            spv_op::COMPOSITE_EXTRACT,
            &[
                Word::spv_id(tid),
                res,
                Word::spv_id(base),
                Word::number(component_a),
                Word::number(component_b),
            ],
            target,
        )
    }

    // ========================================================================
    // Types, Structs, Layouts, Function Types, Pointer Types
    // ========================================================================

    #[inline]
    fn memory_layout_for_storage_class(&self, sc: StorageClass) -> MemoryLayout {
        if matches!(sc, StorageClass::PushConstant | StorageClass::StorageBuffer) {
            MemoryLayout::STD430
        } else {
            MemoryLayout::STD140
        }
    }

    #[inline]
    fn memory_layout_for_variable(&self, var_id: VarId) -> MemoryLayout {
        let v = self.prog.var(var_id);
        let push_constant = (v.layout.flags & layout_flag::PUSH_CONSTANT) != 0;
        let buffer = (v.modifier_flags & modifier_flag::BUFFER) != 0;
        if push_constant || buffer {
            MemoryLayout::STD430
        } else {
            MemoryLayout::STD140
        }
    }

    fn write_struct(
        &mut self,
        type_id: TypeId,
        memory_layout: MemoryLayout,
        storage_class: Option<StorageClass>,
    ) -> SpvId {
        if let Some(&cached) = self.struct_map.get(&type_id) {
            return cached;
        }

        let fields = self.prog.ty(type_id).fields.clone();
        let type_name = self.prog.ty(type_id).name.clone();
        let type_pos = self.prog.ty(type_id).pos;

        let mut words = Vec::with_capacity(1 + fields.len());
        words.push(Word::unique_result());
        for f in &fields {
            let ft = self.get_type(f.type_id, &f.layout, memory_layout, storage_class);
            words.push(Word::spv_id(ft));
        }

        let result_id =
            self.write_cached_instruction(spv_op::TYPE_STRUCT, &words, &mut Target::Constant);
        self.write_inst_1_str(spv_op::NAME, result_id as i32, &type_name, &mut Target::Name);
        self.struct_map.insert(type_id, result_id);

        let is_host_sc = storage_class.map_or(false, StorageClass::is_host_storage_class);

        let mut offset: usize = 0;
        for (idx, field) in fields.iter().enumerate() {
            let i = idx as i32;
            if !memory_layout.is_supported(self.prog, field.type_id) {
                let dname = self.prog.ty(field.type_id).display_name.clone();
                self.error(type_pos, format!("type '{}' is not permitted here", dname));
                return result_id;
            }
            let size = memory_layout.size(self.prog, field.type_id);
            let alignment = memory_layout.alignment(self.prog, field.type_id);
            let field_layout = field.layout;
            if field_layout.offset >= 0 {
                if (field_layout.offset as usize) < offset {
                    self.error(
                        field.pos,
                        format!("offset of field '{}' must be at least {}", field.name, offset),
                    );
                }
                if alignment > 0 && (field_layout.offset as usize) % alignment != 0 {
                    self.error(
                        field.pos,
                        format!(
                            "offset of field '{}' must be a multiple of {}",
                            field.name, alignment
                        ),
                    );
                }
                offset = field_layout.offset as usize;
            } else if alignment > 0 {
                let m = offset % alignment;
                if m != 0 {
                    offset += alignment - m;
                }
            }

            self.write_inst_2_str(
                spv_op::MEMBER_NAME,
                result_id as i32,
                i,
                &field.name,
                &mut Target::Name,
            );
            self.write_field_layout(&field_layout, result_id, i);

            if is_host_sc && field.layout.builtin < 0 {
                self.write_inst_4(
                    spv_op::MEMBER_DECORATE,
                    result_id as i32,
                    i,
                    decoration::OFFSET as i32,
                    offset as i32,
                    &mut Target::Decoration,
                );
            }

            let fty = self.prog.ty(field.type_id);
            let is_mat = fty.is_matrix();
            let is_arr_of_mat = fty.is_array()
                && self
                    .prog
                    .ty(self.prog.component_type_id(field.type_id))
                    .is_matrix();
            if is_host_sc && (is_mat || is_arr_of_mat) {
                let matrix_type = if is_arr_of_mat {
                    self.prog.component_type_id(field.type_id)
                } else {
                    field.type_id
                };
                self.write_inst_3(
                    spv_op::MEMBER_DECORATE,
                    result_id as i32,
                    i,
                    decoration::COL_MAJOR as i32,
                    &mut Target::Decoration,
                );
                let mstride = memory_layout.stride(self.prog, matrix_type);
                self.write_inst_4(
                    spv_op::MEMBER_DECORATE,
                    result_id as i32,
                    i,
                    decoration::MATRIX_STRIDE as i32,
                    mstride as i32,
                    &mut Target::Decoration,
                );
            }

            if !self.prog.ty(field.type_id).high_precision() {
                self.write_inst_3(
                    spv_op::MEMBER_DECORATE,
                    result_id as i32,
                    i,
                    decoration::RELAXED_PRECISION as i32,
                    &mut Target::Decoration,
                );
            }

            offset += size;
            let fty = self.prog.ty(field.type_id);
            if (fty.is_array() || fty.is_struct()) && alignment > 0 && offset % alignment != 0 {
                offset += alignment - offset % alignment;
            }
        }

        result_id
    }

    #[inline]
    fn get_type_default(&mut self, type_id: TypeId) -> SpvId {
        let default_layout = Layout::default();
        self.get_type(type_id, &default_layout, MemoryLayout::STD140, None)
    }

    fn get_type(
        &mut self,
        type_id: TypeId,
        type_layout: &Layout,
        memory_layout: MemoryLayout,
        storage_class: Option<StorageClass>,
    ) -> SpvId {
        let kind = self.prog.ty(type_id).type_kind;
        match kind {
            TypeKind::Void => self.write_cached_instruction(
                spv_op::TYPE_VOID,
                &[Word::result()],
                &mut Target::Constant,
            ),
            TypeKind::Scalar | TypeKind::Literal => {
                let nk = self.prog.ty(type_id).number_kind;
                match nk {
                    NumberKind::Boolean => self.write_cached_instruction(
                        spv_op::TYPE_BOOL,
                        &[Word::result()],
                        &mut Target::Constant,
                    ),
                    NumberKind::Signed => reserved_id::TYPE_INT,
                    NumberKind::Unsigned => self.write_cached_instruction(
                        spv_op::TYPE_INT,
                        &[Word::result(), Word::number(32), Word::number(0)],
                        &mut Target::Constant,
                    ),
                    NumberKind::Float => self.write_cached_instruction(
                        spv_op::TYPE_FLOAT,
                        &[Word::result(), Word::number(32)],
                        &mut Target::Constant,
                    ),
                    NumberKind::Nonnumeric => SPV_ID_NA,
                }
            }
            TypeKind::Vector => {
                let comp = self.prog.component_type_id(type_id);
                let cols = self.prog.ty(type_id).columns;
                let scalar_id = self.get_type(comp, type_layout, memory_layout, storage_class);
                self.write_cached_instruction(
                    spv_op::TYPE_VECTOR,
                    &[Word::result(), Word::spv_id(scalar_id), Word::number(cols)],
                    &mut Target::Constant,
                )
            }
            TypeKind::Matrix => {
                let col_ty = self.prog.index_type(type_id);
                let cols = self.prog.ty(type_id).columns;
                let vec_id = self.get_type(col_ty, type_layout, memory_layout, storage_class);
                self.write_cached_instruction(
                    spv_op::TYPE_MATRIX,
                    &[Word::result(), Word::spv_id(vec_id), Word::number(cols)],
                    &mut Target::Constant,
                )
            }
            TypeKind::Array => {
                let array_mem_layout = if self.caps.force_std430_array_layout {
                    MemoryLayout::STD430
                } else {
                    memory_layout
                };
                if !array_mem_layout.is_supported(self.prog, type_id) {
                    let pos = self.prog.ty(type_id).pos;
                    let dname = self.prog.ty(type_id).display_name.clone();
                    self.error(pos, format!("type '{}' is not permitted here", dname));
                    return SPV_ID_NA;
                }
                let stride = array_mem_layout.stride(self.prog, type_id);
                let comp = self.prog.component_type_id(type_id);
                let elem_spv = self.get_type(comp, type_layout, array_mem_layout, storage_class);
                let is_host_sc =
                    storage_class.map_or(false, StorageClass::is_host_storage_class);
                let is_workgroup = storage_class == Some(StorageClass::Workgroup);
                let stride_key = if is_workgroup {
                    -(stride as i32)
                } else {
                    stride as i32
                };
                let is_unsized = self.prog.ty(type_id).is_unsized_array();
                let cols = self.prog.ty(type_id).columns;
                let result = if is_unsized {
                    self.write_cached_instruction(
                        spv_op::TYPE_RUNTIME_ARRAY,
                        &[Word::keyed_result(stride_key), Word::spv_id(elem_spv)],
                        &mut Target::Constant,
                    )
                } else {
                    let int_ty = self.prog.builtins.int_ty;
                    let count_id = self.write_literal_val(cols as f64, int_ty);
                    self.write_cached_instruction(
                        spv_op::TYPE_ARRAY,
                        &[
                            Word::keyed_result(stride_key),
                            Word::spv_id(elem_spv),
                            Word::spv_id(count_id),
                        ],
                        &mut Target::Constant,
                    )
                };
                if is_host_sc {
                    self.write_cached_instruction(
                        spv_op::DECORATE,
                        &[
                            Word::spv_id(result),
                            Word::spv_id(decoration::ARRAY_STRIDE),
                            Word::number(stride as i32),
                        ],
                        &mut Target::Decoration,
                    );
                }
                result
            }
            TypeKind::Struct => self.write_struct(type_id, memory_layout, storage_class),
            TypeKind::SeparateSampler => self.write_cached_instruction(
                spv_op::TYPE_SAMPLER,
                &[Word::result()],
                &mut Target::Constant,
            ),
            TypeKind::Sampler => {
                let dims = self.prog.ty(type_id).dimensions;
                if dims == spv_dim::DIM_BUFFER {
                    self.add_capability(capability::SAMPLED_BUFFER);
                }
                let tex_ty = self.prog.ty(type_id).texture_type;
                let image_type_id =
                    self.get_type(tex_ty, type_layout, memory_layout, storage_class);
                self.write_cached_instruction(
                    spv_op::TYPE_SAMPLED_IMAGE,
                    &[Word::result(), Word::spv_id(image_type_id)],
                    &mut Target::Constant,
                )
            }
            TypeKind::Texture => {
                let float_ty = self.prog.builtins.float_ty;
                let default_layout = Layout::default();
                let float_type_id =
                    self.get_type(float_ty, &default_layout, memory_layout, storage_class);
                let t = self.prog.ty(type_id);
                let dims = t.dimensions;
                let is_depth = t.is_depth;
                let is_arrayed = t.is_arrayed_texture;
                let is_ms = t.is_multisampled;
                let (format, sampled, res_word) = if dims == spv_dim::DIM_SUBPASS_DATA {
                    (
                        image_format::UNKNOWN,
                        false,
                        Word::reserved_result(reserved_id::TYPE_IMAGE_SUBPASS_DATA),
                    )
                } else {
                    (
                        layout_flags_to_image_format(type_layout.flags),
                        is_sampled_texture_type(t, type_layout.flags),
                        Word::result(),
                    )
                };
                self.write_cached_instruction(
                    spv_op::TYPE_IMAGE,
                    &[
                        res_word,
                        Word::spv_id(float_type_id),
                        Word::number(dims),
                        Word::number(if is_depth { 1 } else { 0 }),
                        Word::number(if is_arrayed { 1 } else { 0 }),
                        Word::number(if is_ms { 1 } else { 0 }),
                        Word::number(if sampled { 1 } else { 2 }),
                        Word::spv_id(format),
                    ],
                    &mut Target::Constant,
                )
            }
            TypeKind::Atomic => self.write_cached_instruction(
                spv_op::TYPE_INT,
                &[Word::result(), Word::number(32), Word::number(0)],
                &mut Target::Constant,
            ),
            _ => SPV_ID_NA,
        }
    }

    fn get_function_type(&mut self, func_id: FuncId) -> SpvId {
        let ret_ty = self.prog.func(func_id).return_type;
        let params = self.prog.func(func_id).params.clone();
        let mut words = Vec::with_capacity(2 + params.len());
        words.push(Word::result());
        let ret_spv = self.get_type_default(ret_ty);
        words.push(Word::spv_id(ret_spv));
        for pvar in params {
            let param_is_specialized = self
                .active_specialization
                .as_ref()
                .map_or(false, |m| m.contains_key(&pvar));
            let ptype_id = self.prog.var(pvar).type_id;
            let playout = self.prog.var(pvar).layout;
            if self.use_texture_sampler_pairs && self.prog.ty(ptype_id).is_sampler() {
                let tex_ty = self.prog.ty(ptype_id).texture_type;
                let t_spv = self.get_function_parameter_type(tex_ty, &playout);
                words.push(Word::spv_id(t_spv));
                if !param_is_specialized {
                    let sampler_ty = self.prog.builtins.sampler_ty;
                    let def_layout = Layout::default();
                    let s_spv = self.get_function_parameter_type(sampler_ty, &def_layout);
                    words.push(Word::spv_id(s_spv));
                }
            } else if !param_is_specialized {
                let p_spv = self.get_function_parameter_type(ptype_id, &playout);
                words.push(Word::spv_id(p_spv));
            }
        }
        self.write_cached_instruction(spv_op::TYPE_FUNCTION, &words, &mut Target::Constant)
    }

    fn get_function_parameter_type(&mut self, param_type: TypeId, param_layout: &Layout) -> SpvId {
        let tk = self.prog.ty(param_type).type_kind;
        let sc = if matches!(
            tk,
            TypeKind::Sampler | TypeKind::SeparateSampler | TypeKind::Texture
        ) {
            StorageClass::UniformConstant
        } else {
            StorageClass::Function
        };
        let ml = self.memory_layout_for_storage_class(sc);
        self.get_pointer_type(param_type, param_layout, ml, sc)
    }

    #[inline]
    fn get_pointer_type_default(&mut self, type_id: TypeId, sc: StorageClass) -> SpvId {
        let def_layout = Layout::default();
        let ml = self.memory_layout_for_storage_class(sc);
        self.get_pointer_type(type_id, &def_layout, ml, sc)
    }

    fn get_pointer_type(
        &mut self,
        type_id: TypeId,
        type_layout: &Layout,
        memory_layout: MemoryLayout,
        sc: StorageClass,
    ) -> SpvId {
        let inner = self.get_type(type_id, type_layout, memory_layout, Some(sc));
        self.write_cached_instruction(
            spv_op::TYPE_POINTER,
            &[
                Word::result(),
                Word::number(sc.to_spv() as i32),
                Word::spv_id(inner),
            ],
            &mut Target::Constant,
        )
    }

    // ========================================================================
    // LValue / StorageClass / AccessChain
    // ========================================================================

    fn get_storage_class(&self, expr_id: ExprId) -> StorageClass {
        match &self.prog.expr(expr_id).node {
            ExprNode::VariableReference { var, .. } => {
                if let Some(ref active) = self.active_specialization {
                    if let Some(&spec_expr) = active.get(var) {
                        if matches!(self.prog.expr(spec_expr).node, ExprNode::FieldAccess { .. }) {
                            return self.get_storage_class(spec_expr);
                        }
                    }
                }
                if self.prog.var(*var).storage != VariableStorage::Global {
                    return StorageClass::Function;
                }
                get_storage_class_for_global_variable(self.prog, *var, StorageClass::Private)
            }
            ExprNode::FieldAccess { base, .. } => self.get_storage_class(*base),
            ExprNode::Index { base, .. } => self.get_storage_class(*base),
            _ => StorageClass::Function,
        }
    }

    fn get_access_chain(&mut self, expr_id: ExprId, target: &mut Target<'_>) -> Vec<SpvId> {
        let node = self.prog.expr(expr_id).node.clone();
        match node {
            ExprNode::Index { base, index } => {
                if let ExprNode::Swizzle {
                    base: sw_base,
                    components,
                } = self.prog.expr(base).node.clone()
                {
                    // Exact match for Transform::RewriteIndexedSwizzle(fContext, indexExpr):
                    // `sw_base[ intN(components...)[index] ]`
                    let mut chain = self.get_access_chain(sw_base, target);
                    let int_ty = self.prog.builtins.int_ty;
                    // Check if `index` is a compile-time constant int (as in IndexExpression::Make):
                    let idx_expr_ir = self.prog.expr(index);
                    let const_idx = if idx_expr_ir.has_const_int {
                        Some(idx_expr_ir.const_int_value)
                    } else {
                        None
                    };
                    if let Some(ci) = const_idx {
                        if ci >= 0 && (ci as usize) < components.len() {
                            let comp_val = components[ci as usize];
                            let lit_id = self.write_literal_val(comp_val as f64, int_ty);
                            chain.push(lit_id);
                            return chain;
                        }
                    }
                    // Dynamic index: `intN(c0, c1, ...)[index]` -> OpVectorExtractDynamic
                    let vec_ty = self.prog.to_compound(int_ty, components.len() as i32);
                    let mut comp_ids = Vec::with_capacity(components.len());
                    for c in components {
                        comp_ids.push(self.write_literal_val(c as f64, int_ty));
                    }
                    let vec_id = self.write_op_composite_construct(vec_ty, &comp_ids, target);
                    let idx_id = self.write_expression(index, target);
                    let extracted = self.next_id(Precision::Default);
                    let int_spv = self.get_type_default(int_ty);
                    self.write_inst_4(
                        spv_op::VECTOR_EXTRACT_DYNAMIC,
                        int_spv as i32,
                        extracted as i32,
                        vec_id as i32,
                        idx_id as i32,
                        target,
                    );
                    chain.push(extracted);
                    return chain;
                }
                let mut chain = self.get_access_chain(base, target);
                let idx_id = self.write_expression(index, target);
                chain.push(idx_id);
                chain
            }
            ExprNode::FieldAccess { base, field_index } => {
                let mut chain = self.get_access_chain(base, target);
                let int_ty = self.prog.builtins.int_ty;
                let idx_id = self.write_literal_val(field_index as f64, int_ty);
                chain.push(idx_id);
                chain
            }
            ExprNode::VariableReference { var, .. } => {
                if let Some(ref active) = self.active_specialization {
                    if let Some(&spec_expr) = active.get(&var) {
                        if matches!(self.prog.expr(spec_expr).node, ExprNode::FieldAccess { .. }) {
                            return self.get_access_chain(spec_expr, target);
                        }
                    }
                }
                let lv = self.get_lvalue(expr_id, target);
                vec![lv.get_pointer()]
            }
            _ => {
                let lv = self.get_lvalue(expr_id, target);
                vec![lv.get_pointer()]
            }
        }
    }

    fn lvalue_load(&mut self, lv: &LValue, target: &mut Target<'_>) -> SpvId {
        match lv {
            LValue::Pointer {
                pointer,
                spv_type,
                precision,
                ..
            } => self.write_op_load(*spv_type, *precision, *pointer, target),
            LValue::Swizzle {
                vec_pointer,
                components,
                base_type,
                swizzle_type,
                ..
            } => {
                let base = self.next_id_for_type(Some(*base_type));
                let base_spv_ty = self.get_type_default(*base_type);
                self.write_inst_3(
                    spv_op::LOAD,
                    base_spv_ty as i32,
                    base as i32,
                    *vec_pointer as i32,
                    target,
                );
                let result = self.next_id_for_type(Some(*base_type));
                let sw_spv_ty = self.get_type_default(*swizzle_type);
                self.write_op_code(
                    spv_op::VECTOR_SHUFFLE,
                    5 + components.len() as i32,
                    target,
                );
                self.push_word(sw_spv_ty as i32, target);
                self.push_word(result as i32, target);
                self.push_word(base as i32, target);
                self.push_word(base as i32, target);
                for &c in components {
                    self.push_word(c as i32, target);
                }
                result
            }
        }
    }

    fn lvalue_store(&mut self, lv: &LValue, value: SpvId, target: &mut Target<'_>) {
        match lv {
            LValue::Pointer {
                pointer,
                is_memory_object,
                storage_class,
                ..
            } => {
                if !*is_memory_object {
                    self.store_cache.clear();
                }
                self.write_op_store(*storage_class, *pointer, value, target);
            }
            LValue::Swizzle {
                vec_pointer,
                components,
                base_type,
                storage_class,
                ..
            } => {
                let base = self.next_id_for_type(Some(*base_type));
                let base_spv_ty = self.get_type_default(*base_type);
                self.write_inst_3(
                    spv_op::LOAD,
                    base_spv_ty as i32,
                    base as i32,
                    *vec_pointer as i32,
                    target,
                );
                let shuffle = self.next_id_for_type(Some(*base_type));
                let cols = self.prog.ty(*base_type).columns;
                self.write_op_code(spv_op::VECTOR_SHUFFLE, 5 + cols, target);
                self.push_word(base_spv_ty as i32, target);
                self.push_word(shuffle as i32, target);
                self.push_word(base as i32, target);
                self.push_word(value as i32, target);
                for i in 0..cols {
                    let mut offset = i;
                    for (j, &c) in components.iter().enumerate() {
                        if c as i32 == i {
                            offset = j as i32 + cols;
                            break;
                        }
                    }
                    self.push_word(offset, target);
                }
                self.write_op_store(*storage_class, *vec_pointer, shuffle, target);
            }
        }
    }

    fn get_lvalue(&mut self, expr_id: ExprId, target: &mut Target<'_>) -> LValue {
        let type_id = self.prog.expr(expr_id).type_id;
        let precision = if self.prog.ty(type_id).high_precision() {
            Precision::Default
        } else {
            Precision::Relaxed
        };
        let node = self.prog.expr(expr_id).node.clone();
        match node {
            ExprNode::VariableReference { var, .. } => {
                if let Some(&uniform_idx) = self.top_level_uniform_map.get(&var) {
                    let member_id = self.next_id(Precision::Default);
                    let ptr_ty = self.get_pointer_type_default(type_id, StorageClass::Uniform);
                    let int_ty = self.prog.builtins.int_ty;
                    let idx_id = self.write_literal_val(uniform_idx as f64, int_ty);
                    let ubo_id = self.uniform_buffer_id;
                    self.write_inst_4(
                        spv_op::ACCESS_CHAIN,
                        ptr_ty as i32,
                        member_id as i32,
                        ubo_id as i32,
                        idx_id as i32,
                        target,
                    );
                    let ml = self.memory_layout_for_variable(var);
                    let def_layout = Layout::default();
                    let spv_ty =
                        self.get_type(type_id, &def_layout, ml, Some(StorageClass::Uniform));
                    return LValue::Pointer {
                        pointer: member_id,
                        is_memory_object: true,
                        spv_type: spv_ty,
                        precision,
                        storage_class: StorageClass::Uniform,
                    };
                }

                let entry = *self.variable_map.get(&var).unwrap_or(&SPV_ID_NA);
                let var_layout = self.prog.var(var).layout;
                if var_layout.builtin == builtin_id::SK_SAMPLEMASKIN
                    || var_layout.builtin == builtin_id::SK_SAMPLEMASK
                {
                    let sc = get_storage_class_for_global_variable(
                        self.prog,
                        var,
                        StorageClass::Private,
                    );
                    let access_id = self.next_id(Precision::Default);
                    let ptr_ty = self.get_pointer_type_default(type_id, sc);
                    let int_ty = self.prog.builtins.int_ty;
                    let idx_id = self.write_literal_val(0.0, int_ty);
                    self.write_inst_4(
                        spv_op::ACCESS_CHAIN,
                        ptr_ty as i32,
                        access_id as i32,
                        entry as i32,
                        idx_id as i32,
                        target,
                    );
                    let def_layout = Layout::default();
                    let spv_ty =
                        self.get_type(type_id, &def_layout, MemoryLayout::STD140, Some(sc));
                    return LValue::Pointer {
                        pointer: access_id,
                        is_memory_object: true,
                        spv_type: spv_ty,
                        precision,
                        storage_class: sc,
                    };
                }

                let sc = self.get_storage_class(expr_id);
                let ml = self.memory_layout_for_variable(var);
                let spv_ty = self.get_type(type_id, &var_layout, ml, Some(sc));
                LValue::Pointer {
                    pointer: entry,
                    is_memory_object: true,
                    spv_type: spv_ty,
                    precision,
                    storage_class: sc,
                }
            }
            ExprNode::Index { .. } | ExprNode::FieldAccess { .. } => {
                let chain = self.get_access_chain(expr_id, target);
                let member = self.next_id(Precision::Default);
                let sc = self.get_storage_class(expr_id);
                let ptr_ty = self.get_pointer_type_default(type_id, sc);
                self.write_op_code(spv_op::ACCESS_CHAIN, 3 + chain.len() as i32, target);
                self.push_word(ptr_ty as i32, target);
                self.push_word(member as i32, target);
                for idx in chain {
                    self.push_word(idx as i32, target);
                }
                let def_layout = Layout::default();
                let ml = self.memory_layout_for_storage_class(sc);
                let spv_ty = self.get_type(type_id, &def_layout, ml, Some(sc));
                LValue::Pointer {
                    pointer: member,
                    is_memory_object: false,
                    spv_type: spv_ty,
                    precision,
                    storage_class: sc,
                }
            }
            ExprNode::Swizzle { base, components } => {
                let mut lvalue = self.get_lvalue(base, target);
                if lvalue.apply_swizzle(&components, type_id) {
                    return lvalue;
                }
                let base_ptr = lvalue.get_pointer();
                if base_ptr == SPV_ID_NA {
                    let pos = self.prog.expr(expr_id).pos;
                    self.error(pos, "unable to retrieve lvalue from swizzle".to_string());
                }
                let sc = self.get_storage_class(base);
                if components.len() == 1 {
                    let member = self.next_id(Precision::Default);
                    let ptr_ty = self.get_pointer_type_default(type_id, sc);
                    let int_ty = self.prog.builtins.int_ty;
                    let idx_id = self.write_literal_val(components[0] as f64, int_ty);
                    self.write_inst_4(
                        spv_op::ACCESS_CHAIN,
                        ptr_ty as i32,
                        member as i32,
                        base_ptr as i32,
                        idx_id as i32,
                        target,
                    );
                    let def_layout = Layout::default();
                    let ml = self.memory_layout_for_storage_class(sc);
                    let spv_ty = self.get_type(type_id, &def_layout, ml, Some(sc));
                    LValue::Pointer {
                        pointer: member,
                        is_memory_object: false,
                        spv_type: spv_ty,
                        precision,
                        storage_class: sc,
                    }
                } else {
                    let base_ty = self.prog.expr(base).type_id;
                    LValue::Swizzle {
                        vec_pointer: base_ptr,
                        components,
                        base_type: base_ty,
                        swizzle_type: type_id,
                        storage_class: sc,
                    }
                }
            }
            _ => {
                let result = self.next_id(Precision::Default);
                let ptr_ty = self.get_pointer_type_default(type_id, StorageClass::Function);
                self.write_inst_3(
                    spv_op::VARIABLE,
                    ptr_ty as i32,
                    result as i32,
                    spv_storage_class::FUNCTION as i32,
                    &mut Target::Variable,
                );
                let val = self.write_expression(expr_id, target);
                self.write_op_store(StorageClass::Function, result, val, target);
                let spv_ty = self.get_type_default(type_id);
                LValue::Pointer {
                    pointer: result,
                    is_memory_object: true,
                    spv_type: spv_ty,
                    precision,
                    storage_class: StorageClass::Function,
                }
            }
        }
    }

    // ========================================================================
    // Expressions
    // ========================================================================

    fn write_expression(&mut self, expr_id: ExprId, target: &mut Target<'_>) -> SpvId {
        let node = self.prog.expr(expr_id).node.clone();
        match node {
            ExprNode::Binary { op, left, right } => {
                self.write_binary_expression(expr_id, op, left, right, target)
            }
            ExprNode::ConstructorArrayCast { arg } => self.write_expression(arg, target),
            ExprNode::ConstructorArray { args } | ExprNode::ConstructorStruct { args } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_composite_constructor(ty, &args, target)
            }
            ExprNode::ConstructorDiagonalMatrix { arg } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_constructor_diagonal_matrix(ty, arg, target)
            }
            ExprNode::ConstructorMatrixResize { arg } => {
                let ty = self.prog.expr(expr_id).type_id;
                let arg_ty = self.prog.expr(arg).type_id;
                let src = self.write_expression(arg, target);
                self.write_matrix_copy(src, arg_ty, ty, target)
            }
            ExprNode::ConstructorScalarCast { arg } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_constructor_scalar_cast(ty, arg, target)
            }
            ExprNode::ConstructorSplat { arg } => {
                let ty = self.prog.expr(expr_id).type_id;
                let val = self.write_expression(arg, target);
                self.splat(ty, val, target)
            }
            ExprNode::ConstructorCompound { args } => {
                let ty = self.prog.expr(expr_id).type_id;
                if self.prog.ty(ty).is_matrix() {
                    self.write_matrix_constructor(ty, &args, target)
                } else {
                    self.write_vector_constructor(ty, &args, target)
                }
            }
            ExprNode::ConstructorCompoundCast { arg } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_constructor_compound_cast(ty, arg, target)
            }
            ExprNode::Empty => SPV_ID_NA,
            ExprNode::FieldAccess { .. } => {
                let lv = self.get_lvalue(expr_id, target);
                self.lvalue_load(&lv, target)
            }
            ExprNode::FunctionCall { func, args } => {
                self.write_function_call(expr_id, func, &args, target)
            }
            ExprNode::Literal { value } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_literal_val(value, ty)
            }
            ExprNode::Prefix { op, operand } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_prefix_expression(ty, op, operand, target)
            }
            ExprNode::Postfix { op, operand } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_postfix_expression(ty, op, operand, target)
            }
            ExprNode::Swizzle { base, components } => {
                self.write_swizzle(base, &components, target)
            }
            ExprNode::VariableReference {
                var,
                const_value_expr,
            } => self.write_variable_reference(expr_id, var, const_value_expr, target),
            ExprNode::Ternary {
                test,
                if_true,
                if_false,
            } => {
                let ty = self.prog.expr(expr_id).type_id;
                self.write_ternary_expression(ty, test, if_true, if_false, target)
            }
            ExprNode::Index { base, index } => {
                let ty = self.prog.expr(expr_id).type_id;
                if self.prog.ty(self.prog.expr(base).type_id).is_vector() {
                    let base_id = self.write_expression(base, target);
                    let idx_id = self.write_expression(index, target);
                    let result = self.next_id(Precision::Default);
                    let spv_ty = self.get_type_default(ty);
                    self.write_inst_4(
                        spv_op::VECTOR_EXTRACT_DYNAMIC,
                        spv_ty as i32,
                        result as i32,
                        base_id as i32,
                        idx_id as i32,
                        target,
                    );
                    return result;
                }
                let lv = self.get_lvalue(expr_id, target);
                self.lvalue_load(&lv, target)
            }
        }
    }

    fn write_literal_val(&mut self, value: f64, type_id: TypeId) -> SpvId {
        match self.prog.ty(type_id).number_kind {
            NumberKind::Float => {
                let float_val = value as f32;
                let bits = float_val.to_bits() as i32;
                self.write_op_constant(type_id, bits)
            }
            NumberKind::Boolean => {
                if value != 0.0 {
                    self.write_op_constant_true(type_id)
                } else {
                    self.write_op_constant_false(type_id)
                }
            }
            _ => self.write_op_constant(type_id, (value as i64) as i32),
        }
    }

    // ========================================================================
    // Intrinsics & Function Calls
    // ========================================================================

    fn vectorize_one(&mut self, arg: ExprId, vector_size: i32, target: &mut Target<'_>) -> SpvId {
        let arg_ty = self.prog.expr(arg).type_id;
        if self.prog.ty(arg_ty).is_scalar() && vector_size > 1 {
            let arg_id = self.write_expression(arg, target);
            let vec_ty = self.prog.to_compound(arg_ty, vector_size);
            return self.splat(vec_ty, arg_id, target);
        }
        self.write_expression(arg, target)
    }

    fn vectorize(&mut self, args: &[ExprId], target: &mut Target<'_>) -> Vec<SpvId> {
        let mut vector_size = 1;
        for &a in args {
            let ty = self.prog.ty(self.prog.expr(a).type_id);
            if ty.is_vector() && vector_size == 1 {
                vector_size = ty.columns;
            }
        }
        let mut result = Vec::with_capacity(args.len());
        for &a in args {
            result.push(self.vectorize_one(a, vector_size, target));
        }
        result
    }

    fn write_glsl_ext_inst(
        &mut self,
        type_id: TypeId,
        id: SpvId,
        float_inst: u32,
        signed_inst: u32,
        unsigned_inst: u32,
        args: &[SpvId],
        target: &mut Target<'_>,
    ) {
        let spv_ty = self.get_type_default(type_id);
        let glsl_ext = self.glsl_extended_instructions;
        let inst = self.pick_by_type(type_id, float_inst, signed_inst, unsigned_inst, SPV_ID_NA);
        self.write_op_code(spv_op::EXT_INST, 5 + args.len() as i32, target);
        self.push_word(spv_ty as i32, target);
        self.push_word(id as i32, target);
        self.push_word(glsl_ext as i32, target);
        self.push_word(inst as i32, target);
        for &a in args {
            self.push_word(a as i32, target);
        }
    }

    fn get_root_variable(&self, mut expr_id: ExprId) -> Option<VarId> {
        loop {
            match &self.prog.expr(expr_id).node {
                ExprNode::VariableReference { var, .. } => return Some(*var),
                ExprNode::Index { base, .. }
                | ExprNode::FieldAccess { base, .. }
                | ExprNode::Swizzle { base, .. } => expr_id = *base,
                _ => return None,
            }
        }
    }

    fn is_sampled_texture_expr(&self, expr_id: ExprId) -> bool {
        let flags = self
            .get_root_variable(expr_id)
            .map_or(0, |v| self.prog.var(v).layout.flags & layout_flag::ALL_PIXEL_FORMATS);
        let ty = self.prog.ty(self.prog.expr(expr_id).type_id);
        is_sampled_texture_type(ty, flags)
    }

    fn write_extract_image(
        &mut self,
        image: SpvId,
        type_id: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        if self.prog.ty(type_id).type_kind == TypeKind::Sampler {
            let extracted = self.next_id(Precision::Default);
            let tex_ty = self.prog.ty(type_id).texture_type;
            let image_type = self.get_type_default(tex_ty);
            self.write_inst_3(
                spv_op::IMAGE,
                image_type as i32,
                extracted as i32,
                image as i32,
                target,
            );
            return extracted;
        }
        image
    }

    fn write_intrinsic_call(
        &mut self,
        call_expr_id: ExprId,
        func_id: FuncId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let pos = self.prog.expr(call_expr_id).pos;
        let call_type = self.prog.expr(call_expr_id).type_id;
        let ik = self.prog.func(func_id).intrinsic_kind;
        if ik.is_subgroup_intrinsic() && !self.caps.subgroup_support {
            let fname = self.prog.func(func_id).name.clone();
            self.error(pos, format!("'{}' not supported", fname));
            return SPV_ID_NA;
        }
        let intrinsic = get_intrinsic(ik);
        if intrinsic.op_kind == IntrinsicOpcodeKind::Invalid {
            let fdesc = self.prog.func(func_id).description.clone();
            self.error(pos, format!("unsupported intrinsic '{}'", fdesc));
            return SPV_ID_NA;
        }

        let mut intrinsic_id = intrinsic.float_op;
        if !args.is_empty() && intrinsic.op_kind != IntrinsicOpcodeKind::Special {
            let arg0_ty = self.prog.expr(args[0]).type_id;
            intrinsic_id = self.pick_by_type(
                arg0_ty,
                intrinsic.float_op,
                intrinsic.signed_op,
                intrinsic.unsigned_op,
                intrinsic.bool_op,
            );
        }

        match intrinsic.op_kind {
            IntrinsicOpcodeKind::GlslStd450 => {
                let result = self.next_id_for_type(Some(call_type));
                let mut arg_ids = Vec::with_capacity(args.len());
                let mut temp_vars = Vec::new();
                for i in 0..args.len() {
                    self.write_function_call_argument(
                        &mut arg_ids,
                        func_id,
                        args,
                        i,
                        &mut temp_vars,
                        None,
                        target,
                    );
                }
                let spv_ty = self.get_type_default(call_type);
                let glsl_ext = self.glsl_extended_instructions;
                self.write_op_code(spv_op::EXT_INST, 5 + arg_ids.len() as i32, target);
                self.push_word(spv_ty as i32, target);
                self.push_word(result as i32, target);
                self.push_word(glsl_ext as i32, target);
                self.push_word(intrinsic_id, target);
                for id in arg_ids {
                    self.push_word(id as i32, target);
                }
                self.copy_back_temp_vars(&temp_vars, target);
                result
            }
            IntrinsicOpcodeKind::Spirv => {
                if intrinsic_id == spv_op::DOT as i32
                    && self.prog.ty(self.prog.expr(args[0]).type_id).is_scalar()
                {
                    intrinsic_id = spv_op::F_MUL as i32;
                }
                let result = self.next_id_for_type(Some(call_type));
                let mut arg_ids = Vec::with_capacity(args.len());
                let mut temp_vars = Vec::new();
                for i in 0..args.len() {
                    self.write_function_call_argument(
                        &mut arg_ids,
                        func_id,
                        args,
                        i,
                        &mut temp_vars,
                        None,
                        target,
                    );
                }
                if !self.prog.ty(call_type).is_void() {
                    let spv_ty = self.get_type_default(call_type);
                    self.write_op_code(intrinsic_id as u32, 3 + args.len() as i32, target);
                    self.push_word(spv_ty as i32, target);
                    self.push_word(result as i32, target);
                } else {
                    self.write_op_code(intrinsic_id as u32, 1 + args.len() as i32, target);
                }
                for id in arg_ids {
                    self.push_word(id as i32, target);
                }
                self.copy_back_temp_vars(&temp_vars, target);
                result
            }
            IntrinsicOpcodeKind::Special => self.write_special_intrinsic(
                call_expr_id,
                func_id,
                args,
                special_from_i32(intrinsic_id),
                target,
            ),
            IntrinsicOpcodeKind::Invalid => {
                let fdesc = self.prog.func(func_id).description.clone();
                self.error(pos, format!("unsupported intrinsic '{}'", fdesc));
                SPV_ID_NA
            }
        }
    }

    fn write_special_intrinsic(
        &mut self,
        call_expr_id: ExprId,
        func_id: FuncId,
        args: &[ExprId],
        kind: SpecialIntrinsic,
        target: &mut Target<'_>,
    ) -> SpvId {
        let pos = self.prog.expr(call_expr_id).pos;
        let call_type = self.prog.expr(call_expr_id).type_id;
        let mut result: SpvId = 0;

        match kind {
            SpecialIntrinsic::Atan => {
                result = self.next_id_for_type(Some(call_type));
                let mut arg_ids = Vec::with_capacity(args.len());
                for &a in args {
                    arg_ids.push(self.write_expression(a, target));
                }
                let spv_ty = self.get_type_default(call_type);
                let glsl_ext = self.glsl_extended_instructions;
                let op = if arg_ids.len() == 2 {
                    glsl_std_450::ATAN2
                } else {
                    glsl_std_450::ATAN
                };
                self.write_op_code(spv_op::EXT_INST, 5 + arg_ids.len() as i32, target);
                self.push_word(spv_ty as i32, target);
                self.push_word(result as i32, target);
                self.push_word(glsl_ext as i32, target);
                self.push_word(op as i32, target);
                for id in arg_ids {
                    self.push_word(id as i32, target);
                }
            }
            SpecialIntrinsic::SampledImage => {
                result = self.next_id_for_type(Some(call_type));
                let img = self.write_expression(args[0], target);
                let sampler = self.write_expression(args[1], target);
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_4(
                    spv_op::SAMPLED_IMAGE,
                    spv_ty as i32,
                    result as i32,
                    img as i32,
                    sampler as i32,
                    target,
                );
            }
            SpecialIntrinsic::SubpassLoad => {
                result = self.next_id_for_type(Some(call_type));
                let img = self.write_expression(args[0], target);
                let int_ty = self.prog.builtins.int_ty;
                let int2_ty = self.prog.builtins.int2_ty;
                let zero = self.write_literal_val(0.0, int_ty);
                let coords = self.write_op_composite_construct(int2_ty, &[zero, zero], target);
                let spv_ty = self.get_type_default(call_type);
                if args.len() == 1 {
                    self.write_inst_4(
                        spv_op::IMAGE_READ,
                        spv_ty as i32,
                        result as i32,
                        img as i32,
                        coords as i32,
                        target,
                    );
                } else {
                    let sample = self.write_expression(args[1], target);
                    self.write_inst_6(
                        spv_op::IMAGE_READ,
                        spv_ty as i32,
                        result as i32,
                        img as i32,
                        coords as i32,
                        image_operands::SAMPLE as i32,
                        sample as i32,
                        target,
                    );
                }
            }
            SpecialIntrinsic::Texture => {
                let mut op = spv_op::IMAGE_SAMPLE_IMPLICIT_LOD;
                let arg0_dims = self.prog.ty(self.prog.expr(args[0]).type_id).dimensions;
                let arg1_ty = self.prog.expr(args[1]).type_id;
                let b = self.prog.builtins;
                match arg0_dims {
                    spv_dim::DIM_1D if self.prog.types_match_exact(arg1_ty, b.float2_ty) => {
                        op = spv_op::IMAGE_SAMPLE_PROJ_IMPLICIT_LOD;
                    }
                    spv_dim::DIM_2D if self.prog.types_match_exact(arg1_ty, b.float3_ty) => {
                        op = spv_op::IMAGE_SAMPLE_PROJ_IMPLICIT_LOD;
                    }
                    spv_dim::DIM_3D if self.prog.types_match_exact(arg1_ty, b.float4_ty) => {
                        op = spv_op::IMAGE_SAMPLE_PROJ_IMPLICIT_LOD;
                    }
                    _ => {}
                }
                let avoid_relaxed = op == spv_op::IMAGE_SAMPLE_IMPLICIT_LOD
                    && self.caps.cannot_use_relaxed_precision_on_image_sample;
                result = self.next_id_for_type(if avoid_relaxed { None } else { Some(call_type) });
                let spv_ty = self.get_type_default(call_type);
                let sampler = self.write_expression(args[0], target);
                let uv = self.write_expression(args[1], target);
                if args.len() == 3 {
                    let bias = self.write_expression(args[2], target);
                    self.write_inst_6(
                        op,
                        spv_ty as i32,
                        result as i32,
                        sampler as i32,
                        uv as i32,
                        image_operands::BIAS as i32,
                        bias as i32,
                        target,
                    );
                } else if self.settings.sharpen_textures {
                    let lod_bias = self.write_literal_val(SHARPEN_TEXTURES_BIAS as f64, b.float_ty);
                    self.write_inst_6(
                        op,
                        spv_ty as i32,
                        result as i32,
                        sampler as i32,
                        uv as i32,
                        image_operands::BIAS as i32,
                        lod_bias as i32,
                        target,
                    );
                } else {
                    self.write_inst_4(
                        op,
                        spv_ty as i32,
                        result as i32,
                        sampler as i32,
                        uv as i32,
                        target,
                    );
                }
            }
            SpecialIntrinsic::TextureGrad => {
                result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                let sampler = self.write_expression(args[0], target);
                let uv = self.write_expression(args[1], target);
                let dpdx = self.write_expression(args[2], target);
                let dpdy = self.write_expression(args[3], target);
                self.write_inst_7(
                    spv_op::IMAGE_SAMPLE_EXPLICIT_LOD,
                    spv_ty as i32,
                    result as i32,
                    sampler as i32,
                    uv as i32,
                    image_operands::GRAD as i32,
                    dpdx as i32,
                    dpdy as i32,
                    target,
                );
            }
            SpecialIntrinsic::TextureLod => {
                result = self.next_id_for_type(Some(call_type));
                let arg1_ty = self.prog.expr(args[1]).type_id;
                let op = if self.prog.types_match_exact(arg1_ty, self.prog.builtins.float3_ty) {
                    spv_op::IMAGE_SAMPLE_PROJ_EXPLICIT_LOD
                } else {
                    spv_op::IMAGE_SAMPLE_EXPLICIT_LOD
                };
                let spv_ty = self.get_type_default(call_type);
                let sampler = self.write_expression(args[0], target);
                let uv = self.write_expression(args[1], target);
                let lod = self.write_expression(args[2], target);
                self.write_inst_6(
                    op,
                    spv_ty as i32,
                    result as i32,
                    sampler as i32,
                    uv as i32,
                    image_operands::LOD as i32,
                    lod as i32,
                    target,
                );
            }
            SpecialIntrinsic::TextureRead => {
                result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                let mut image = self.write_expression(args[0], target);
                let coord = self.write_expression(args[1], target);
                let arg0_ty = self.prog.expr(args[0]).type_id;
                if self.is_sampled_texture_expr(args[0]) {
                    image = self.write_extract_image(image, arg0_ty, target);
                    let int_ty = self.prog.builtins.int_ty;
                    let lod0 = self.write_op_constant(int_ty, 0);
                    self.write_inst_6(
                        spv_op::IMAGE_FETCH,
                        spv_ty as i32,
                        result as i32,
                        image as i32,
                        coord as i32,
                        image_operands::LOD as i32,
                        lod0 as i32,
                        target,
                    );
                } else {
                    self.write_inst_4(
                        spv_op::IMAGE_READ,
                        spv_ty as i32,
                        result as i32,
                        image as i32,
                        coord as i32,
                        target,
                    );
                }
            }
            SpecialIntrinsic::TextureWrite => {
                let image = self.write_expression(args[0], target);
                let coord = self.write_expression(args[1], target);
                let texel = self.write_expression(args[2], target);
                self.write_inst_3(
                    spv_op::IMAGE_WRITE,
                    image as i32,
                    coord as i32,
                    texel as i32,
                    target,
                );
            }
            SpecialIntrinsic::TextureSize => {
                result = self.next_id_for_type(Some(call_type));
                self.add_capability(capability::IMAGE_QUERY);
                let dims_ty = self.get_type_default(call_type);
                let mut image = self.write_expression(args[0], target);
                let arg0_ty = self.prog.expr(args[0]).type_id;
                image = self.write_extract_image(image, arg0_ty, target);
                if self.is_sampled_texture_expr(args[0]) {
                    let int_ty = self.prog.builtins.int_ty;
                    let lod0 = self.write_op_constant(int_ty, 0);
                    self.write_inst_4(
                        spv_op::IMAGE_QUERY_SIZE_LOD,
                        dims_ty as i32,
                        result as i32,
                        image as i32,
                        lod0 as i32,
                        target,
                    );
                } else {
                    self.write_inst_3(
                        spv_op::IMAGE_QUERY_SIZE,
                        dims_ty as i32,
                        result as i32,
                        image as i32,
                        target,
                    );
                }
            }
            SpecialIntrinsic::TextureWidth | SpecialIntrinsic::TextureHeight => {
                result = self.next_id_for_type(Some(call_type));
                self.add_capability(capability::IMAGE_QUERY);
                let uint2_ty = self.prog.builtins.uint2_ty;
                let dims_ty = self.get_type_default(uint2_ty);
                let dims = self.next_id_for_type(Some(call_type));
                let mut image = self.write_expression(args[0], target);
                let arg0_ty = self.prog.expr(args[0]).type_id;
                image = self.write_extract_image(image, arg0_ty, target);
                if self.is_sampled_texture_expr(args[0]) {
                    let int_ty = self.prog.builtins.int_ty;
                    let lod0 = self.write_op_constant(int_ty, 0);
                    self.write_inst_4(
                        spv_op::IMAGE_QUERY_SIZE_LOD,
                        dims_ty as i32,
                        dims as i32,
                        image as i32,
                        lod0 as i32,
                        target,
                    );
                } else {
                    self.write_inst_3(
                        spv_op::IMAGE_QUERY_SIZE,
                        dims_ty as i32,
                        dims as i32,
                        image as i32,
                        target,
                    );
                }
                let spv_ty = self.get_type_default(call_type);
                let index = if kind == SpecialIntrinsic::TextureWidth {
                    0
                } else {
                    1
                };
                self.write_inst_4(
                    spv_op::COMPOSITE_EXTRACT,
                    spv_ty as i32,
                    result as i32,
                    dims as i32,
                    index,
                    target,
                );
            }
            SpecialIntrinsic::Mod => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                let op_ty = self.prog.expr(args[0]).type_id;
                let op = self.pick_by_type(
                    op_ty,
                    spv_op::F_MOD,
                    spv_op::S_MOD,
                    spv_op::U_MOD,
                    spv_op::UNDEF,
                );
                let spv_ty = self.get_type_default(op_ty);
                self.write_inst_4(
                    op,
                    spv_ty as i32,
                    result as i32,
                    vargs[0] as i32,
                    vargs[1] as i32,
                    target,
                );
            }
            SpecialIntrinsic::DFdy => {
                result = self.next_id_for_type(Some(call_type));
                let fn_id = self.write_expression(args[0], target);
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_3(spv_op::D_PDY, spv_ty as i32, result as i32, fn_id as i32, target);
                if !self.settings.force_no_rt_flip {
                    self.add_rt_flip_uniform(pos);
                    let cols = self.prog.ty(call_type).columns as usize;
                    let comps = vec![1i8; cols]; // SwizzleComponent::Y == 1
                    let rt_flip_expr = self.make_rt_flip_expr();
                    let rt_flip_y = self.write_swizzle(rt_flip_expr, &comps, target);
                    let flipped = self.next_id_for_type(Some(call_type));
                    let spv_ty2 = self.get_type_default(call_type);
                    self.write_inst_4(
                        spv_op::F_MUL,
                        spv_ty2 as i32,
                        flipped as i32,
                        result as i32,
                        rt_flip_y as i32,
                        target,
                    );
                    result = flipped;
                }
            }
            SpecialIntrinsic::Clamp => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::F_CLAMP,
                    glsl_std_450::S_CLAMP,
                    glsl_std_450::U_CLAMP,
                    &vargs,
                    target,
                );
            }
            SpecialIntrinsic::Max => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::F_MAX,
                    glsl_std_450::S_MAX,
                    glsl_std_450::U_MAX,
                    &vargs,
                    target,
                );
            }
            SpecialIntrinsic::Min => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::F_MIN,
                    glsl_std_450::S_MIN,
                    glsl_std_450::U_MIN,
                    &vargs,
                    target,
                );
            }
            SpecialIntrinsic::Mix => {
                result = self.next_id_for_type(Some(call_type));
                // IMPORTANT: SkSL C++ ALWAYS calls vectorize(arguments) first, even for bool mix!
                let vargs = self.vectorize(args, target);
                let arg2_comp = self
                    .prog
                    .component_type_id(self.prog.expr(args[2]).type_id);
                if self.prog.ty(arg2_comp).is_boolean() {
                    let false_id = self.write_expression(args[0], target);
                    let true_id = self.write_expression(args[1], target);
                    let cond_id = self.write_expression(args[2], target);
                    let arg0_ty = self.prog.expr(args[0]).type_id;
                    let spv_ty = self.get_type_default(arg0_ty);
                    self.write_inst_5(
                        spv_op::SELECT,
                        spv_ty as i32,
                        result as i32,
                        cond_id as i32,
                        true_id as i32,
                        false_id as i32,
                        target,
                    );
                } else {
                    self.write_glsl_ext_inst(
                        call_type,
                        result,
                        glsl_std_450::F_MIX,
                        spv_op::UNDEF,
                        spv_op::UNDEF,
                        &vargs,
                        target,
                    );
                }
            }
            SpecialIntrinsic::Saturate => {
                result = self.next_id_for_type(Some(call_type));
                let width = self.prog.ty(self.prog.expr(args[0]).type_id).columns;
                let a0 = self.vectorize_one(args[0], width, target);
                let float_ty = self.prog.builtins.float_ty;
                let zero_lit = self.write_literal_val(0.0, float_ty);
                let zero = if width > 1 {
                    let vt = self.prog.to_compound(float_ty, width);
                    self.splat(vt, zero_lit, target)
                } else {
                    zero_lit
                };
                let one_lit = self.write_literal_val(1.0, float_ty);
                let one = if width > 1 {
                    let vt = self.prog.to_compound(float_ty, width);
                    self.splat(vt, one_lit, target)
                } else {
                    one_lit
                };
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::F_CLAMP,
                    glsl_std_450::S_CLAMP,
                    glsl_std_450::U_CLAMP,
                    &[a0, zero, one],
                    target,
                );
            }
            SpecialIntrinsic::SmoothStep => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::SMOOTH_STEP,
                    spv_op::UNDEF,
                    spv_op::UNDEF,
                    &vargs,
                    target,
                );
            }
            SpecialIntrinsic::Step => {
                result = self.next_id_for_type(Some(call_type));
                let vargs = self.vectorize(args, target);
                self.write_glsl_ext_inst(
                    call_type,
                    result,
                    glsl_std_450::STEP,
                    spv_op::UNDEF,
                    spv_op::UNDEF,
                    &vargs,
                    target,
                );
            }
            SpecialIntrinsic::MatrixCompMult => {
                let lhs = self.write_expression(args[0], target);
                let rhs = self.write_expression(args[1], target);
                result = self.write_componentwise_matrix_binary(
                    call_type,
                    lhs,
                    rhs,
                    spv_op::F_MUL,
                    target,
                );
            }
            SpecialIntrinsic::AtomicAdd
            | SpecialIntrinsic::AtomicLoad
            | SpecialIntrinsic::AtomicMax
            | SpecialIntrinsic::AtomicMin
            | SpecialIntrinsic::AtomicStore => {
                // Note: C++ allocates result ID even for AtomicStore!
                result = self.next_id_for_type(Some(call_type));
                result = self.write_atomic_intrinsic(call_type, args, kind, result, target);
            }
            SpecialIntrinsic::StorageBarrier | SpecialIntrinsic::WorkgroupBarrier => {
                let uint_ty = self.prog.builtins.uint_ty;
                let scope_id = self.write_op_constant(uint_ty, scope::WORKGROUP as i32);
                let mem_sem = if kind == SpecialIntrinsic::StorageBarrier {
                    memory_semantics::ACQUIRE_RELEASE | memory_semantics::UNIFORM_MEMORY
                } else {
                    memory_semantics::ACQUIRE_RELEASE | memory_semantics::WORKGROUP_MEMORY
                };
                let mem_sem_id = self.write_op_constant(uint_ty, mem_sem as i32);
                self.write_inst_3(
                    spv_op::CONTROL_BARRIER,
                    scope_id as i32,
                    scope_id as i32,
                    mem_sem_id as i32,
                    target,
                );
            }
            SpecialIntrinsic::WorkgroupUniformLoad => {
                let uint_ty = self.prog.builtins.uint_ty;
                let scope_id = self.write_op_constant(uint_ty, scope::WORKGROUP as i32);
                let mem_sem =
                    memory_semantics::ACQUIRE_RELEASE | memory_semantics::WORKGROUP_MEMORY;
                let mem_sem_id = self.write_op_constant(uint_ty, mem_sem as i32);
                self.write_inst_3(
                    spv_op::CONTROL_BARRIER,
                    scope_id as i32,
                    scope_id as i32,
                    mem_sem_id as i32,
                    target,
                );
                let lv = self.get_lvalue(args[0], target);
                result = self.lvalue_load(&lv, target);
                self.write_inst_3(
                    spv_op::CONTROL_BARRIER,
                    scope_id as i32,
                    scope_id as i32,
                    mem_sem_id as i32,
                    target,
                );
            }
            SpecialIntrinsic::Subgroup => {
                result = self.write_subgroup_intrinsic(call_type, func_id, args, target);
            }
        }
        result
    }

    fn write_subgroup_intrinsic(
        &mut self,
        call_type: TypeId,
        func_id: FuncId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        self.add_capability(capability::GROUP_NON_UNIFORM);
        let uint_ty = self.prog.builtins.uint_ty;
        let scope_id = self.write_op_constant(uint_ty, scope::SUBGROUP as i32);
        let ik = self.prog.func(func_id).intrinsic_kind;

        match ik {
            IntrinsicKind::SubgroupAll | IntrinsicKind::SubgroupAny => {
                self.add_capability(capability::GROUP_NON_UNIFORM_VOTE);
                let op = if ik == IntrinsicKind::SubgroupAll {
                    spv_op::GROUP_NON_UNIFORM_ALL
                } else {
                    spv_op::GROUP_NON_UNIFORM_ANY
                };
                let value = self.write_expression(args[0], target);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_4(
                    op,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    value as i32,
                    target,
                );
                result
            }
            IntrinsicKind::SubgroupBallot => {
                self.add_capability(capability::GROUP_NON_UNIFORM_BALLOT);
                let value = self.write_expression(args[0], target);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_4(
                    spv_op::GROUP_NON_UNIFORM_BALLOT,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    value as i32,
                    target,
                );
                result
            }
            IntrinsicKind::SubgroupBroadcast => {
                self.add_capability(capability::GROUP_NON_UNIFORM_BALLOT);
                let value = self.write_expression(args[0], target);
                let id_val = self.prog.expr(args[1]).const_int_value as i32;
                let id_id = self.write_op_constant(uint_ty, id_val);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_5(
                    spv_op::GROUP_NON_UNIFORM_BROADCAST,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    value as i32,
                    id_id as i32,
                    target,
                );
                result
            }
            IntrinsicKind::SubgroupBroadcastFirst => {
                self.add_capability(capability::GROUP_NON_UNIFORM_BALLOT);
                let value = self.write_expression(args[0], target);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_4(
                    spv_op::GROUP_NON_UNIFORM_BROADCAST_FIRST,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    value as i32,
                    target,
                );
                result
            }
            IntrinsicKind::SubgroupShuffle => {
                self.add_capability(capability::GROUP_NON_UNIFORM_SHUFFLE);
                let value = self.write_expression(args[0], target);
                let id = self.write_expression(args[1], target);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_5(
                    spv_op::GROUP_NON_UNIFORM_SHUFFLE,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    value as i32,
                    id as i32,
                    target,
                );
                result
            }
            IntrinsicKind::SubgroupAdd
            | IntrinsicKind::SubgroupMin
            | IntrinsicKind::SubgroupMax
            | IntrinsicKind::SubgroupInclusiveAdd
            | IntrinsicKind::SubgroupExclusiveAdd => {
                self.add_capability(capability::GROUP_NON_UNIFORM_ARITHMETIC);
                let op = match ik {
                    IntrinsicKind::SubgroupMin => self.pick_by_type(
                        call_type,
                        spv_op::GROUP_NON_UNIFORM_F_MIN,
                        spv_op::GROUP_NON_UNIFORM_S_MIN,
                        spv_op::GROUP_NON_UNIFORM_U_MIN,
                        spv_op::NOP,
                    ),
                    IntrinsicKind::SubgroupMax => self.pick_by_type(
                        call_type,
                        spv_op::GROUP_NON_UNIFORM_F_MAX,
                        spv_op::GROUP_NON_UNIFORM_S_MAX,
                        spv_op::GROUP_NON_UNIFORM_U_MAX,
                        spv_op::NOP,
                    ),
                    _ => self.pick_by_type(
                        call_type,
                        spv_op::GROUP_NON_UNIFORM_F_ADD,
                        spv_op::GROUP_NON_UNIFORM_I_ADD,
                        spv_op::GROUP_NON_UNIFORM_I_ADD,
                        spv_op::NOP,
                    ),
                };
                let gop = match ik {
                    IntrinsicKind::SubgroupInclusiveAdd => group_op::INCLUSIVE_SCAN,
                    IntrinsicKind::SubgroupExclusiveAdd => group_op::EXCLUSIVE_SCAN,
                    _ => group_op::REDUCE,
                };
                let value = self.write_expression(args[0], target);
                let result = self.next_id_for_type(Some(call_type));
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_5(
                    op,
                    spv_ty as i32,
                    result as i32,
                    scope_id as i32,
                    gop as i32,
                    value as i32,
                    target,
                );
                result
            }
            _ => SPV_ID_NA,
        }
    }

    fn write_atomic_intrinsic(
        &mut self,
        call_type: TypeId,
        args: &[ExprId],
        kind: SpecialIntrinsic,
        result_id: SpvId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let atomic_ptr = self.get_lvalue(args[0], target);
        let atomic_ptr_id = atomic_ptr.get_pointer();
        if atomic_ptr_id == SPV_ID_NA {
            return SPV_ID_NA;
        }
        let memory_scope = match atomic_ptr.storage_class() {
            StorageClass::Uniform | StorageClass::StorageBuffer => scope::DEVICE,
            StorageClass::Workgroup => scope::WORKGROUP,
            _ => return SPV_ID_NA,
        };
        let uint_ty = self.prog.builtins.uint_ty;
        let memory_scope_id = self.write_op_constant(uint_ty, memory_scope as i32);
        let relaxed_mem_order_id =
            self.write_op_constant(uint_ty, memory_semantics::NONE as i32);

        match kind {
            SpecialIntrinsic::AtomicAdd => {
                let spv_ty = self.get_type_default(call_type);
                let val = self.write_expression(args[1], target);
                self.write_inst_6(
                    spv_op::ATOMIC_I_ADD,
                    spv_ty as i32,
                    result_id as i32,
                    atomic_ptr_id as i32,
                    memory_scope_id as i32,
                    relaxed_mem_order_id as i32,
                    val as i32,
                    target,
                );
            }
            SpecialIntrinsic::AtomicLoad => {
                let spv_ty = self.get_type_default(call_type);
                self.write_inst_5(
                    spv_op::ATOMIC_LOAD,
                    spv_ty as i32,
                    result_id as i32,
                    atomic_ptr_id as i32,
                    memory_scope_id as i32,
                    relaxed_mem_order_id as i32,
                    target,
                );
            }
            SpecialIntrinsic::AtomicMax => {
                let spv_ty = self.get_type_default(call_type);
                let val = self.write_expression(args[1], target);
                self.write_inst_6(
                    spv_op::ATOMIC_U_MAX,
                    spv_ty as i32,
                    result_id as i32,
                    atomic_ptr_id as i32,
                    memory_scope_id as i32,
                    relaxed_mem_order_id as i32,
                    val as i32,
                    target,
                );
            }
            SpecialIntrinsic::AtomicMin => {
                let spv_ty = self.get_type_default(call_type);
                let val = self.write_expression(args[1], target);
                self.write_inst_6(
                    spv_op::ATOMIC_U_MIN,
                    spv_ty as i32,
                    result_id as i32,
                    atomic_ptr_id as i32,
                    memory_scope_id as i32,
                    relaxed_mem_order_id as i32,
                    val as i32,
                    target,
                );
            }
            SpecialIntrinsic::AtomicStore => {
                let val = self.write_expression(args[1], target);
                self.write_inst_4(
                    spv_op::ATOMIC_STORE,
                    atomic_ptr_id as i32,
                    memory_scope_id as i32,
                    relaxed_mem_order_id as i32,
                    val as i32,
                    target,
                );
            }
            _ => {}
        }
        result_id
    }

    fn write_function_call_argument(
        &mut self,
        arg_list: &mut Vec<SpvId>,
        func_id: FuncId,
        args: &[ExprId],
        arg_index: usize,
        temp_vars: &mut Vec<TempVar>,
        specialized_params: Option<&[bool]>,
        target: &mut Target<'_>,
    ) {
        let arg = args[arg_index];
        let param_var = self.prog.func(func_id).params[arg_index];
        let param_is_specialized = specialized_params.map_or(false, |s| s[arg_index]);
        let param_flags = self.prog.var(param_var).modifier_flags;
        let param_ty = self.prog.var(param_var).type_id;
        let func_is_intrinsic = self.prog.func(func_id).intrinsic_kind.is_intrinsic();

        if param_is_specialized
            && !(self.prog.ty(param_ty).is_sampler() && self.use_texture_sampler_pairs)
        {
            return;
        }

        let arg_ty = self.prog.expr(arg).type_id;
        let arg_tk = self.prog.ty(arg_ty).type_kind;
        if let ExprNode::VariableReference { var, .. } = self.prog.expr(arg).node {
            if matches!(
                arg_tk,
                TypeKind::Sampler | TypeKind::SeparateSampler | TypeKind::Texture
            ) {
                if self.use_texture_sampler_pairs && self.prog.ty(self.prog.var(var).type_id).is_sampler() {
                    if let Some(&(tex_var, samp_var)) = self.synthesized_sampler_map.get(&var) {
                        let img = self.variable_map[&tex_var];
                        arg_list.push(img);
                        if !param_is_specialized {
                            let sampler = self.variable_map[&samp_var];
                            arg_list.push(sampler);
                        }
                        return;
                    }
                }
                let entry = self.variable_map[&var];
                arg_list.push(entry);
                return;
            }
        }

        let mut tmp_val_id = SPV_ID_NA;
        let tmp_var: SpvId;
        if is_out(param_flags) {
            let lv = self.get_lvalue(arg, target);
            if is_in(param_flags) {
                tmp_val_id = self.lvalue_load(&lv, target);
            }
            tmp_var = self.next_id_for_type(Some(arg_ty));
            temp_vars.push(TempVar {
                spv_id: tmp_var,
                type_id: arg_ty,
                lvalue: lv,
            });
        } else if func_is_intrinsic {
            arg_list.push(self.write_expression(arg, target));
            return;
        } else {
            tmp_val_id = self.write_expression(arg, target);
            tmp_var = self.next_id(Precision::Default);
        }

        let ptr_ty = self.get_pointer_type_default(arg_ty, StorageClass::Function);
        self.write_inst_3(
            spv_op::VARIABLE,
            ptr_ty as i32,
            tmp_var as i32,
            spv_storage_class::FUNCTION as i32,
            &mut Target::Variable,
        );
        if tmp_val_id != SPV_ID_NA {
            self.write_op_store(StorageClass::Function, tmp_var, tmp_val_id, target);
        }
        arg_list.push(tmp_var);
    }

    fn copy_back_temp_vars(&mut self, temp_vars: &[TempVar], target: &mut Target<'_>) {
        for tv in temp_vars {
            let load = self.next_id_for_type(Some(tv.type_id));
            let spv_ty = self.get_type_default(tv.type_id);
            self.write_inst_3(
                spv_op::LOAD,
                spv_ty as i32,
                load as i32,
                tv.spv_id as i32,
                target,
            );
            self.lvalue_store(&tv.lvalue, load, target);
        }
    }

    fn find_specialized_parameters_for_function(&self, func_id: FuncId) -> Vec<bool> {
        let params = &self.prog.func(func_id).params;
        let mut res = vec![false; params.len()];
        if let Some(specs) = self.prog.specialization_map.get(&func_id) {
            if let Some(first) = specs.first() {
                for (i, &pvar) in params.iter().enumerate() {
                    if first.mappings.iter().any(|m| m.param_var == pvar) {
                        res[i] = true;
                    }
                }
            }
        }
        res
    }

    fn write_function_call(
        &mut self,
        call_expr_id: ExprId,
        func_id: FuncId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let f = self.prog.func(func_id);
        if f.intrinsic_kind.is_intrinsic() && !f.has_definition {
            return self.write_intrinsic_call(call_expr_id, func_id, args, target);
        }

        let spec_index = self
            .prog
            .specialized_call_map
            .get(&(call_expr_id, self.active_specialization_index))
            .copied()
            .unwrap_or(UNSPECIALIZED);

        let Some(&entry) = self.function_map.get(&(func_id, spec_index)) else {
            let pos = self.prog.expr(call_expr_id).pos;
            let fdesc = self.prog.func(func_id).description.clone();
            self.error(pos, format!("function '{}' is not defined", fdesc));
            return SPV_ID_NA;
        };

        let specialized_params = self.find_specialized_parameters_for_function(func_id);
        let mut temp_vars = Vec::new();
        let mut arg_ids = Vec::with_capacity(args.len());
        for i in 0..args.len() {
            self.write_function_call_argument(
                &mut arg_ids,
                func_id,
                args,
                i,
                &mut temp_vars,
                Some(&specialized_params),
                target,
            );
        }
        let result = self.next_id(Precision::Default);
        let call_type = self.prog.expr(call_expr_id).type_id;
        let spv_ty = self.get_type_default(call_type);
        self.write_op_code(spv_op::FUNCTION_CALL, 4 + arg_ids.len() as i32, target);
        self.push_word(spv_ty as i32, target);
        self.push_word(result as i32, target);
        self.push_word(entry as i32, target);
        for id in arg_ids {
            self.push_word(id as i32, target);
        }
        self.copy_back_temp_vars(&temp_vars, target);
        result
    }

    // ========================================================================
    // Casts & Constructors
    // ========================================================================

    fn cast_scalar_to_type(
        &mut self,
        input_id: SpvId,
        input_type: TypeId,
        output_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        match self.prog.ty(output_type).number_kind {
            NumberKind::Float => {
                self.cast_scalar_to_float(input_id, input_type, output_type, target)
            }
            NumberKind::Signed => {
                self.cast_scalar_to_signed_int(input_id, input_type, output_type, target)
            }
            NumberKind::Unsigned => {
                self.cast_scalar_to_unsigned_int(input_id, input_type, output_type, target)
            }
            NumberKind::Boolean => {
                self.cast_scalar_to_boolean(input_id, input_type, output_type, target)
            }
            NumberKind::Nonnumeric => {
                let in_d = self.prog.ty(input_type).display_name.clone();
                let out_d = self.prog.ty(output_type).display_name.clone();
                self.error(
                    Position::invalid(),
                    format!("unsupported cast: {} to {}", in_d, out_d),
                );
                input_id
            }
        }
    }

    fn cast_scalar_to_float(
        &mut self,
        input_id: SpvId,
        input_type: TypeId,
        output_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let in_nk = self.prog.ty(input_type).number_kind;
        if in_nk == NumberKind::Float {
            return input_id;
        }
        let result = self.next_id_for_type(Some(output_type));
        let out_spv = self.get_type_default(output_type);
        match in_nk {
            NumberKind::Boolean => {
                let fty = self.prog.builtins.float_ty;
                let one = self.write_literal_val(1.0, fty);
                let zero = self.write_literal_val(0.0, fty);
                self.write_inst_5(
                    spv_op::SELECT,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    one as i32,
                    zero as i32,
                    target,
                );
            }
            NumberKind::Signed => {
                self.write_inst_3(
                    spv_op::CONVERT_S_TO_F,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            NumberKind::Unsigned => {
                self.write_inst_3(
                    spv_op::CONVERT_U_TO_F,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            _ => return SPV_ID_NA,
        }
        result
    }

    fn cast_scalar_to_signed_int(
        &mut self,
        input_id: SpvId,
        input_type: TypeId,
        output_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let in_nk = self.prog.ty(input_type).number_kind;
        if in_nk == NumberKind::Signed {
            return input_id;
        }
        let result = self.next_id_for_type(Some(output_type));
        let out_spv = self.get_type_default(output_type);
        match in_nk {
            NumberKind::Boolean => {
                let ity = self.prog.builtins.int_ty;
                let one = self.write_literal_val(1.0, ity);
                let zero = self.write_literal_val(0.0, ity);
                self.write_inst_5(
                    spv_op::SELECT,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    one as i32,
                    zero as i32,
                    target,
                );
            }
            NumberKind::Float => {
                self.write_inst_3(
                    spv_op::CONVERT_F_TO_S,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            NumberKind::Unsigned => {
                self.write_inst_3(
                    spv_op::BITCAST,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            _ => return SPV_ID_NA,
        }
        result
    }

    fn cast_scalar_to_unsigned_int(
        &mut self,
        input_id: SpvId,
        input_type: TypeId,
        output_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let in_nk = self.prog.ty(input_type).number_kind;
        if in_nk == NumberKind::Unsigned {
            return input_id;
        }
        let result = self.next_id_for_type(Some(output_type));
        let out_spv = self.get_type_default(output_type);
        match in_nk {
            NumberKind::Boolean => {
                let uty = self.prog.builtins.uint_ty;
                let one = self.write_literal_val(1.0, uty);
                let zero = self.write_literal_val(0.0, uty);
                self.write_inst_5(
                    spv_op::SELECT,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    one as i32,
                    zero as i32,
                    target,
                );
            }
            NumberKind::Float => {
                self.write_inst_3(
                    spv_op::CONVERT_F_TO_U,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            NumberKind::Signed => {
                self.write_inst_3(
                    spv_op::BITCAST,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    target,
                );
            }
            _ => return SPV_ID_NA,
        }
        result
    }

    fn cast_scalar_to_boolean(
        &mut self,
        input_id: SpvId,
        input_type: TypeId,
        output_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let in_nk = self.prog.ty(input_type).number_kind;
        if in_nk == NumberKind::Boolean {
            return input_id;
        }
        let result = self.next_id(Precision::Default);
        let out_spv = self.get_type_default(output_type);
        let b = self.prog.builtins;
        match in_nk {
            NumberKind::Signed => {
                let zero = self.write_literal_val(0.0, b.int_ty);
                self.write_inst_4(
                    spv_op::I_NOT_EQUAL,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    zero as i32,
                    target,
                );
            }
            NumberKind::Unsigned => {
                let zero = self.write_literal_val(0.0, b.uint_ty);
                self.write_inst_4(
                    spv_op::I_NOT_EQUAL,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    zero as i32,
                    target,
                );
            }
            NumberKind::Float => {
                let zero = self.write_literal_val(0.0, b.float_ty);
                self.write_inst_4(
                    spv_op::F_UNORD_NOT_EQUAL,
                    out_spv as i32,
                    result as i32,
                    input_id as i32,
                    zero as i32,
                    target,
                );
            }
            _ => return SPV_ID_NA,
        }
        result
    }

    fn write_matrix_copy(
        &mut self,
        src: SpvId,
        src_type: TypeId,
        dst_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let src_cols = self.prog.ty(src_type).columns;
        let src_rows = self.prog.ty(src_type).rows;
        let dst_cols = self.prog.ty(dst_type).columns;
        let dst_rows = self.prog.ty(dst_type).rows;
        let src_comp = self.prog.component_type_id(src_type);
        let dst_comp = self.prog.component_type_id(dst_type);
        let src_col_ty = self.prog.to_compound(src_comp, src_rows);
        let dst_col_ty = self.prog.to_compound(dst_comp, dst_rows);
        let dst_col_spv = self.get_type_default(dst_col_ty);
        let zero_id = self.write_literal_val(0.0, dst_comp);
        let one_id = self.write_literal_val(1.0, dst_comp);

        let mut columns = Vec::with_capacity(dst_cols as usize);
        for i in 0..dst_cols {
            if i < src_cols {
                let src_col = self.write_op_composite_extract(src_col_ty, src, i, target);
                let dst_col = if src_rows == dst_rows {
                    src_col
                } else if dst_rows > src_rows {
                    let mut vals = Vec::with_capacity(dst_rows as usize);
                    vals.push(src_col);
                    for j in src_rows..dst_rows {
                        vals.push(if i == j { one_id } else { zero_id });
                    }
                    self.write_op_composite_construct(dst_col_ty, &vals, target)
                } else {
                    let dc = self.next_id_for_type(Some(dst_type));
                    self.write_op_code(spv_op::VECTOR_SHUFFLE, 5 + dst_rows, target);
                    self.push_word(dst_col_spv as i32, target);
                    self.push_word(dc as i32, target);
                    self.push_word(src_col as i32, target);
                    self.push_word(src_col as i32, target);
                    for j in 0..dst_rows {
                        self.push_word(j, target);
                    }
                    dc
                };
                columns.push(dst_col);
            } else {
                let mut vals = Vec::with_capacity(dst_rows as usize);
                for j in 0..dst_rows {
                    vals.push(if i == j { one_id } else { zero_id });
                }
                columns.push(self.write_op_composite_construct(dst_col_ty, &vals, target));
            }
        }
        self.write_op_composite_construct(dst_type, &columns, target)
    }

    fn add_column_entry(
        &mut self,
        column_type: TypeId,
        current_column: &mut Vec<SpvId>,
        column_ids: &mut Vec<SpvId>,
        rows: i32,
        entry: SpvId,
        target: &mut Target<'_>,
    ) {
        current_column.push(entry);
        if current_column.len() == rows as usize {
            let col_id = self.write_op_composite_construct(column_type, current_column, target);
            column_ids.push(col_id);
            current_column.clear();
        }
    }

    fn write_matrix_constructor(
        &mut self,
        type_id: TypeId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let arg0_ty = self.prog.expr(args[0]).type_id;
        let mut arg_ids = Vec::with_capacity(args.len());
        for &a in args {
            arg_ids.push(self.write_expression(a, target));
        }

        if arg_ids.len() == 1 && self.prog.ty(arg0_ty).is_vector() {
            let comp_ty = self.prog.component_type_id(type_id);
            let mut v = [0u32; 4];
            for i in 0..4 {
                v[i] = self.write_op_composite_extract(comp_ty, arg_ids[0], i as i32, target);
            }
            let vec_ty = self.prog.column_type(type_id);
            let v0v1 = self.write_op_composite_construct(vec_ty, &[v[0], v[1]], target);
            let v2v3 = self.write_op_composite_construct(vec_ty, &[v[2], v[3]], target);
            return self.write_op_composite_construct(type_id, &[v0v1, v2v3], target);
        }

        let rows = self.prog.ty(type_id).rows;
        let col_ty = self.prog.column_type(type_id);
        let mut column_ids = Vec::with_capacity(4);
        let mut current_column = Vec::with_capacity(4);
        for (i, &arg_expr) in args.iter().enumerate() {
            let aty_id = self.prog.expr(arg_expr).type_id;
            let aty_is_vec = self.prog.ty(aty_id).is_vector();
            let aty_cols = self.prog.ty(aty_id).columns;
            if current_column.is_empty() && aty_is_vec && aty_cols == rows {
                column_ids.push(arg_ids[i]);
            } else if aty_cols == 1 {
                self.add_column_entry(
                    col_ty,
                    &mut current_column,
                    &mut column_ids,
                    rows,
                    arg_ids[i],
                    target,
                );
            } else {
                let acomp = self.prog.component_type_id(aty_id);
                for j in 0..aty_cols {
                    let sw = self.write_op_composite_extract(acomp, arg_ids[i], j, target);
                    self.add_column_entry(
                        col_ty,
                        &mut current_column,
                        &mut column_ids,
                        rows,
                        sw,
                        target,
                    );
                }
            }
        }
        self.write_op_composite_construct(type_id, &column_ids, target)
    }

    fn write_vector_constructor(
        &mut self,
        type_id: TypeId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let comp_ty = self.prog.component_type_id(type_id);
        let mut spv_args = Vec::with_capacity(4);
        for &a in args {
            let aty_id = self.prog.expr(a).type_id;
            let is_mat = self.prog.ty(aty_id).is_matrix();
            let is_vec = self.prog.ty(aty_id).is_vector();
            let cols = self.prog.ty(aty_id).columns;
            let val = self.write_expression(a, target);
            if is_mat {
                for j in 0..4 {
                    spv_args.push(self.write_op_composite_extract_2(
                        comp_ty,
                        val,
                        j / 2,
                        j % 2,
                        target,
                    ));
                }
            } else if is_vec {
                for j in 0..cols {
                    spv_args.push(self.write_op_composite_extract(comp_ty, val, j, target));
                }
            } else {
                spv_args.push(val);
            }
        }
        self.write_op_composite_construct(type_id, &spv_args, target)
    }

    fn write_composite_constructor(
        &mut self,
        type_id: TypeId,
        args: &[ExprId],
        target: &mut Target<'_>,
    ) -> SpvId {
        let mut spv_args = Vec::with_capacity(args.len());
        for &a in args {
            spv_args.push(self.write_expression(a, target));
        }
        self.write_op_composite_construct(type_id, &spv_args, target)
    }

    fn write_constructor_scalar_cast(
        &mut self,
        type_id: TypeId,
        arg: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let arg_ty = self.prog.expr(arg).type_id;
        if self.prog.ty(self.prog.component_type_id(type_id)).number_kind
            == self.prog.ty(self.prog.component_type_id(arg_ty)).number_kind
        {
            return self.write_expression(arg, target);
        }
        let expr_id = self.write_expression(arg, target);
        self.cast_scalar_to_type(expr_id, arg_ty, type_id, target)
    }

    fn write_constructor_compound_cast(
        &mut self,
        ctor_type: TypeId,
        arg: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let arg_ty = self.prog.expr(arg).type_id;
        let composite_id = self.write_expression(arg, target);
        if self
            .prog
            .ty(self.prog.component_type_id(ctor_type))
            .number_kind
            == self.prog.ty(self.prog.component_type_id(arg_ty)).number_kind
        {
            return composite_id;
        }
        if self.prog.ty(ctor_type).is_matrix() {
            return self.write_matrix_copy(composite_id, arg_ty, ctor_type, target);
        }
        let src_ty = self.prog.component_type_id(arg_ty);
        let dst_ty = self.prog.component_type_id(ctor_type);
        let cols = self.prog.ty(arg_ty).columns;
        let mut spv_args = Vec::with_capacity(cols as usize);
        for index in 0..cols {
            let comp_id = self.write_op_composite_extract(src_ty, composite_id, index, target);
            spv_args.push(self.cast_scalar_to_type(comp_id, src_ty, dst_ty, target));
        }
        self.write_op_composite_construct(ctor_type, &spv_args, target)
    }

    fn write_constructor_diagonal_matrix(
        &mut self,
        type_id: TypeId,
        arg: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let diagonal = self.write_expression(arg, target);
        let float_ty = self.prog.builtins.float_ty;
        let zero_id = self.write_literal_val(0.0, float_ty);
        let vec_ty = self.prog.column_type(type_id);
        let cols = self.prog.ty(type_id).columns;
        let rows = self.prog.ty(type_id).rows;
        let mut column_ids = Vec::with_capacity(cols as usize);
        let mut arguments = vec![0u32; rows as usize];
        for column in 0..cols {
            for row in 0..rows {
                arguments[row as usize] = if row == column { diagonal } else { zero_id };
            }
            column_ids.push(self.write_op_composite_construct(vec_ty, &arguments, target));
        }
        self.write_op_composite_construct(type_id, &column_ids, target)
    }

    fn splat(&mut self, type_id: TypeId, mut id: SpvId, target: &mut Target<'_>) -> SpvId {
        let ty = self.prog.ty(type_id);
        if ty.is_scalar() {
            return id;
        }
        let is_matrix = ty.is_matrix();
        let vec_size = if is_matrix { ty.rows } else { ty.columns };
        let cols = ty.columns;
        let comp = self.prog.component_type_id(type_id);
        let vec_ty = self.prog.to_compound(comp, vec_size);
        let vals = vec![id; vec_size as usize];
        id = self.write_op_composite_construct(vec_ty, &vals, target);
        if is_matrix {
            let mat_args = vec![id; cols as usize];
            id = self.write_op_composite_construct(type_id, &mat_args, target);
        }
        id
    }

    // ========================================================================
    // Variable References & Swizzles
    // ========================================================================

    fn push_synthetic_var(&mut self, var: VarIr) -> VarId {
        let id = self.prog.vars.len() as VarId;
        self.prog.vars.push(var);
        id
    }

    fn push_synthetic_expr(&mut self, expr: ExprIr) -> ExprId {
        let id = self.prog.exprs.len() as ExprId;
        self.prog.exprs.push(expr);
        id
    }

    fn make_var_ref_expr(&mut self, var_id: VarId) -> ExprId {
        let ty = self.prog.var(var_id).type_id;
        self.push_synthetic_expr(ExprIr {
            pos: Position::invalid(),
            type_id: ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: var_id,
                const_value_expr: INVALID_ID,
            },
        })
    }

    fn make_rt_flip_expr(&mut self) -> ExprId {
        let (intf_var, field_idx) = self.rt_flip_field.expect("rt_flip_field not initialized");
        let base_expr = self.make_var_ref_expr(intf_var);
        let float2_ty = self.prog.builtins.float2_ty;
        self.push_synthetic_expr(ExprIr {
            pos: Position::invalid(),
            type_id: float2_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::FieldAccess {
                base: base_expr,
                field_index: field_idx,
            },
        })
    }

    fn get_or_create_device_fragcoords_var(&mut self) -> VarId {
        if let Some(v) = self.device_fragcoords_var {
            return v;
        }
        let mut layout = Layout::default();
        layout.builtin = builtin_id::DEVICE_FRAGCOORDS;
        let float4_ty = self.prog.builtins.float4_ty;
        let v = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: "$device_FragCoords".to_string(),
            layout,
            type_id: float4_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Global,
            is_builtin: true,
        });
        self.device_fragcoords_var = Some(v);
        v
    }

    fn get_or_create_device_clockwise_var(&mut self) -> VarId {
        if let Some(v) = self.device_clockwise_var {
            return v;
        }
        let mut layout = Layout::default();
        layout.builtin = builtin_id::DEVICE_CLOCKWISE;
        let bool_ty = self.prog.builtins.bool_ty;
        let v = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: "$device_Clockwise".to_string(),
            layout,
            type_id: bool_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Global,
            is_builtin: true,
        });
        self.device_clockwise_var = Some(v);
        v
    }

    fn load_builtin_var(&mut self, var_opt: Option<VarId>, target: &mut Target<'_>) -> SpvId {
        let Some(var_id) = var_opt else {
            return SPV_ID_NA;
        };
        let ref_expr = self.make_var_ref_expr(var_id);
        let lv = self.get_lvalue(ref_expr, target);
        self.lvalue_load(&lv, target)
    }

    fn write_variable_reference(
        &mut self,
        expr_id: ExprId,
        var_id: VarId,
        const_value_expr: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let pos = self.prog.expr(expr_id).pos;
        let builtin = self.prog.var(var_id).layout.builtin;
        if builtin_id::is_subgroup_builtin(builtin) && !self.caps.subgroup_support {
            let vname = self.prog.var(var_id).name.clone();
            self.error(pos, format!("'{}' not supported", vname));
            return SPV_ID_NA;
        }
        match builtin {
            builtin_id::DEVICE_FRAGCOORDS => {
                let v = self.prog.builtin_frag_coord_var;
                self.load_builtin_var(v, target)
            }
            builtin_id::DEVICE_CLOCKWISE => {
                let v = self.prog.builtin_clockwise_var;
                self.load_builtin_var(v, target)
            }
            builtin_id::SK_SECONDARYFRAGCOLOR => {
                if self.caps.dual_source_blending_support {
                    let v = self.prog.builtin_secondary_frag_color_var;
                    self.load_builtin_var(v, target)
                } else {
                    self.error(pos, "'sk_SecondaryFragColor' not supported".to_string());
                    SPV_ID_NA
                }
            }
            builtin_id::SK_FRAGCOORD => {
                if self.settings.force_no_rt_flip {
                    let v = self.prog.builtin_frag_coord_var;
                    return self.load_builtin_var(v, target);
                }
                self.add_rt_flip_uniform(pos);
                let dev_var = self.get_or_create_device_fragcoords_var();
                let dev_expr = self.make_var_ref_expr(dev_var);
                let rt_flip_expr = self.make_rt_flip_expr();
                let rt_flip_x = self.write_swizzle(rt_flip_expr, &[0], target);
                let rt_flip_y = self.write_swizzle(rt_flip_expr, &[1], target);
                let dev_x = self.write_swizzle(dev_expr, &[0], target);
                let dev_y = self.write_swizzle(dev_expr, &[1], target);
                let dev_zw = self.write_swizzle(dev_expr, &[2, 3], target);
                let b = self.prog.builtins;
                let mut flipped_y = self.write_binary_expr_vals(
                    b.float_ty,
                    rt_flip_y,
                    OperatorKind::Star,
                    b.float_ty,
                    dev_y,
                    b.float_ty,
                    target,
                );
                flipped_y = self.write_binary_expr_vals(
                    b.float_ty,
                    rt_flip_x,
                    OperatorKind::Plus,
                    b.float_ty,
                    flipped_y,
                    b.float_ty,
                    target,
                );
                self.write_op_composite_construct(b.float4_ty, &[dev_x, flipped_y, dev_zw], target)
            }
            builtin_id::SK_CLOCKWISE => {
                if self.settings.force_no_rt_flip {
                    let v = self.prog.builtin_clockwise_var;
                    return self.load_builtin_var(v, target);
                }
                self.add_rt_flip_uniform(pos);
                let dev_var = self.get_or_create_device_clockwise_var();
                let rt_flip_expr = self.make_rt_flip_expr();
                let rt_flip_y = self.write_swizzle(rt_flip_expr, &[1], target);
                let b = self.prog.builtins;
                let zero = self.write_literal_val(0.0, b.float_ty);
                let positive_rt_flip = self.write_binary_expr_vals(
                    b.float_ty,
                    rt_flip_y,
                    OperatorKind::Gt,
                    b.float_ty,
                    zero,
                    b.bool_ty,
                    target,
                );
                let dev_expr = self.make_var_ref_expr(dev_var);
                let dev_clockwise_id = self.write_expression(dev_expr, target);
                self.write_binary_expr_vals(
                    b.bool_ty,
                    positive_rt_flip,
                    OperatorKind::LogicalXor,
                    b.bool_ty,
                    dev_clockwise_id,
                    b.bool_ty,
                    target,
                )
            }
            _ => {
                if const_value_expr != INVALID_ID {
                    return self.write_expression(const_value_expr, target);
                }
                let var_ty = self.prog.var(var_id).type_id;
                if self.use_texture_sampler_pairs && self.prog.ty(var_ty).is_sampler() {
                    if let Some(&(tex_var, samp_var)) = self.synthesized_sampler_map.get(&var_id) {
                        let img_ptr = self.variable_map[&tex_var];
                        let samp_ptr = self.variable_map[&samp_var];
                        let tex_ty = self.prog.var(tex_var).type_id;
                        let samp_ty = self.prog.var(samp_var).type_id;
                        let tex_spv_ty = self.get_type_default(tex_ty);
                        let img = self.write_op_load(tex_spv_ty, Precision::Default, img_ptr, target);
                        let samp_spv_ty = self.get_type_default(samp_ty);
                        let sampler =
                            self.write_op_load(samp_spv_ty, Precision::Default, samp_ptr, target);
                        let result = self.next_id(Precision::Default);
                        let combined_spv_ty = self.get_type_default(var_ty);
                        self.write_inst_4(
                            spv_op::SAMPLED_IMAGE,
                            combined_spv_ty as i32,
                            result as i32,
                            img as i32,
                            sampler as i32,
                            target,
                        );
                        return result;
                    }
                }
                let lv = self.get_lvalue(expr_id, target);
                self.lvalue_load(&lv, target)
            }
        }
    }

    fn write_swizzle(
        &mut self,
        base_expr: ExprId,
        components: &[i8],
        target: &mut Target<'_>,
    ) -> SpvId {
        let count = components.len();
        let base_comp = self
            .prog
            .component_type_id(self.prog.expr(base_expr).type_id);
        let type_id = self.prog.to_compound(base_comp, count as i32);
        let base = self.write_expression(base_expr, target);
        if count == 1 {
            return self.write_op_composite_extract(type_id, base, components[0] as i32, target);
        }
        let result = self.next_id_for_type(Some(type_id));
        let spv_ty = self.get_type_default(type_id);
        self.write_op_code(spv_op::VECTOR_SHUFFLE, 5 + count as i32, target);
        self.push_word(spv_ty as i32, target);
        self.push_word(result as i32, target);
        self.push_word(base as i32, target);
        self.push_word(base as i32, target);
        for &c in components {
            self.push_word(c as i32, target);
        }
        result
    }

    // ========================================================================
    // Binary / Unary / Ternary / Logical / Comparison Operations
    // ========================================================================

    fn write_binary_operation(
        &mut self,
        result_type: TypeId,
        operand_type: TypeId,
        lhs: SpvId,
        rhs: SpvId,
        componentwise_if_matrix: bool,
        if_float: u32,
        if_int: u32,
        if_uint: u32,
        if_bool: u32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let op = self.pick_by_type(operand_type, if_float, if_int, if_uint, if_bool);
        if op == spv_op::UNDEF {
            let pos = self.prog.ty(operand_type).pos;
            let dname = self.prog.ty(operand_type).display_name.clone();
            self.error(
                pos,
                format!("unsupported operand for binary expression: {}", dname),
            );
            return SPV_ID_NA;
        }
        if componentwise_if_matrix && self.prog.ty(operand_type).is_matrix() {
            return self.write_componentwise_matrix_binary(result_type, lhs, rhs, op, target);
        }
        let result = self.next_id_for_type(Some(result_type));
        let spv_ty = self.get_type_default(result_type);
        self.write_inst_4(
            op,
            spv_ty as i32,
            result as i32,
            lhs as i32,
            rhs as i32,
            target,
        );
        result
    }

    fn fold_to_bool(
        &mut self,
        id: SpvId,
        operand_type: TypeId,
        op: u32,
        target: &mut Target<'_>,
    ) -> SpvId {
        if self.prog.ty(operand_type).is_vector() {
            let result = self.next_id(Precision::Default);
            let bool_spv = self.get_type_default(self.prog.builtins.bool_ty);
            self.write_inst_3(op, bool_spv as i32, result as i32, id as i32, target);
            return result;
        }
        id
    }

    fn write_matrix_comparison(
        &mut self,
        operand_type: TypeId,
        lhs: SpvId,
        rhs: SpvId,
        float_op: u32,
        int_op: u32,
        vec_merge_op: u32,
        merge_op: u32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let compare_op = if self.is_float(operand_type) {
            float_op
        } else {
            int_op
        };
        let rows = self.prog.ty(operand_type).rows;
        let cols = self.prog.ty(operand_type).columns;
        let comp = self.prog.component_type_id(operand_type);
        let col_ty = self.prog.to_compound(comp, rows);
        let bool_ty = self.prog.builtins.bool_ty;
        let bvec_ty = self.prog.to_compound(bool_ty, rows);
        let bvec_spv = self.get_type_default(bvec_ty);
        let bool_spv = self.get_type_default(bool_ty);
        let mut result: SpvId = 0;
        for i in 0..cols {
            let col_l = self.write_op_composite_extract(col_ty, lhs, i, target);
            let col_r = self.write_op_composite_extract(col_ty, rhs, i, target);
            let compare = self.next_id_for_type(Some(operand_type));
            self.write_inst_4(
                compare_op,
                bvec_spv as i32,
                compare as i32,
                col_l as i32,
                col_r as i32,
                target,
            );
            let merge = self.next_id(Precision::Default);
            self.write_inst_3(
                vec_merge_op,
                bool_spv as i32,
                merge as i32,
                compare as i32,
                target,
            );
            if result != 0 {
                let next = self.next_id(Precision::Default);
                self.write_inst_4(
                    merge_op,
                    bool_spv as i32,
                    next as i32,
                    result as i32,
                    merge as i32,
                    target,
                );
                result = next;
            } else {
                result = merge;
            }
        }
        result
    }

    fn write_componentwise_matrix_unary(
        &mut self,
        operand_type: TypeId,
        operand: SpvId,
        op: u32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let col_ty = self.prog.column_type(operand_type);
        let col_spv = self.get_type_default(col_ty);
        let cols = self.prog.ty(operand_type).columns;
        let mut columns = Vec::with_capacity(cols as usize);
        for i in 0..cols {
            let src_col = self.write_op_composite_extract(col_ty, operand, i, target);
            let dst_col = self.next_id_for_type(Some(operand_type));
            self.write_inst_3(op, col_spv as i32, dst_col as i32, src_col as i32, target);
            columns.push(dst_col);
        }
        self.write_op_composite_construct(operand_type, &columns, target)
    }

    fn write_componentwise_matrix_binary(
        &mut self,
        operand_type: TypeId,
        lhs: SpvId,
        rhs: SpvId,
        op: u32,
        target: &mut Target<'_>,
    ) -> SpvId {
        let col_ty = self.prog.column_type(operand_type);
        let col_spv = self.get_type_default(col_ty);
        let cols = self.prog.ty(operand_type).columns;
        let mut columns = Vec::with_capacity(cols as usize);
        for i in 0..cols {
            let col_l = self.write_op_composite_extract(col_ty, lhs, i, target);
            let col_r = self.write_op_composite_extract(col_ty, rhs, i, target);
            let dst_col = self.next_id_for_type(Some(operand_type));
            self.write_inst_4(
                op,
                col_spv as i32,
                dst_col as i32,
                col_l as i32,
                col_r as i32,
                target,
            );
            columns.push(dst_col);
        }
        self.write_op_composite_construct(operand_type, &columns, target)
    }

    fn write_reciprocal(&mut self, type_id: TypeId, value: SpvId, target: &mut Target<'_>) -> SpvId {
        let one = self.write_literal_val(1.0, type_id);
        let recip = self.next_id_for_type(Some(type_id));
        let spv_ty = self.get_type_default(type_id);
        self.write_inst_4(
            spv_op::F_DIV,
            spv_ty as i32,
            recip as i32,
            one as i32,
            value as i32,
            target,
        );
        recip
    }

    fn write_decomposed_matrix_vector_multiply(
        &mut self,
        left_type: TypeId,
        lhs: SpvId,
        right_type: TypeId,
        rhs: SpvId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let mut sum = SPV_ID_NA;
        let col_ty = self.prog.column_type(left_type);
        let scalar_ty = self.prog.component_type_id(right_type);
        let rows = self.prog.ty(left_type).rows;
        for n in 0..rows {
            let mat_n = self.write_op_composite_extract(col_ty, lhs, n, target);
            let vec_n = self.write_op_composite_extract(scalar_ty, rhs, n, target);
            let product = self.write_binary_expr_vals(
                col_ty,
                mat_n,
                OperatorKind::Star,
                scalar_ty,
                vec_n,
                col_ty,
                target,
            );
            if sum == SPV_ID_NA {
                sum = product;
            } else {
                sum = self.write_binary_expr_vals(
                    col_ty,
                    sum,
                    OperatorKind::Plus,
                    col_ty,
                    product,
                    col_ty,
                    target,
                );
            }
        }
        sum
    }

    fn merge_comparisons(
        &mut self,
        comparison: SpvId,
        all_comparisons: SpvId,
        op: OperatorKind,
        target: &mut Target<'_>,
    ) -> SpvId {
        if all_comparisons == SPV_ID_NA {
            return comparison;
        }
        let bool_ty = self.prog.builtins.bool_ty;
        let bool_spv = self.get_type_default(bool_ty);
        let logical_op = self.next_id_for_type(Some(bool_ty));
        match op {
            OperatorKind::EqEq => {
                self.write_inst_4(
                    spv_op::LOGICAL_AND,
                    bool_spv as i32,
                    logical_op as i32,
                    comparison as i32,
                    all_comparisons as i32,
                    target,
                );
            }
            OperatorKind::Neq => {
                self.write_inst_4(
                    spv_op::LOGICAL_OR,
                    bool_spv as i32,
                    logical_op as i32,
                    comparison as i32,
                    all_comparisons as i32,
                    target,
                );
            }
            _ => return SPV_ID_NA,
        }
        logical_op
    }

    fn write_array_comparison(
        &mut self,
        array_type: TypeId,
        lhs: SpvId,
        op: OperatorKind,
        rhs: SpvId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let comp_ty = self.prog.component_type_id(array_type);
        let array_size = self.prog.ty(array_type).columns;
        let bool_ty = self.prog.builtins.bool_ty;
        let mut all_cmp = SPV_ID_NA;
        for index in 0..array_size {
            let item_l = self.write_op_composite_extract(comp_ty, lhs, index, target);
            let item_r = self.write_op_composite_extract(comp_ty, rhs, index, target);
            let cmp =
                self.write_binary_expr_vals(comp_ty, item_l, op, comp_ty, item_r, bool_ty, target);
            all_cmp = self.merge_comparisons(cmp, all_cmp, op, target);
        }
        all_cmp
    }

    fn write_struct_comparison(
        &mut self,
        struct_type: TypeId,
        lhs: SpvId,
        op: OperatorKind,
        rhs: SpvId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let field_types: Vec<TypeId> = self
            .prog
            .ty(struct_type)
            .fields
            .iter()
            .map(|f| f.type_id)
            .collect();
        let bool_ty = self.prog.builtins.bool_ty;
        let mut all_cmp = SPV_ID_NA;
        for (index, field_ty) in field_types.into_iter().enumerate() {
            let field_l = self.write_op_composite_extract(field_ty, lhs, index as i32, target);
            let field_r = self.write_op_composite_extract(field_ty, rhs, index as i32, target);
            let cmp = self.write_binary_expr_vals(
                field_ty, field_l, op, field_ty, field_r, bool_ty, target,
            );
            all_cmp = self.merge_comparisons(cmp, all_cmp, op, target);
        }
        all_cmp
    }

    fn write_binary_expr_vals(
        &mut self,
        left_type: TypeId,
        mut lhs: SpvId,
        op: OperatorKind,
        right_type: TypeId,
        mut rhs: SpvId,
        result_type: TypeId,
        target: &mut Target<'_>,
    ) -> SpvId {
        if op == OperatorKind::Comma {
            return rhs;
        }
        let operand_type: TypeId;
        if self.types_match(left_type, right_type) {
            operand_type = left_type;
        } else {
            let lt = self.prog.ty(left_type);
            let rt = self.prog.ty(right_type);
            let lt_vec = lt.is_vector();
            let lt_num = lt.is_number();
            let lt_mat = lt.is_matrix();
            let lt_cols = lt.columns;
            let rt_vec = rt.is_vector();
            let rt_num = rt.is_number();
            let rt_mat = rt.is_matrix();
            let rt_cols = rt.columns;

            if lt_vec && rt_num {
                let res_is_float = self
                    .prog
                    .ty(self.prog.component_type_id(result_type))
                    .is_float();
                if res_is_float {
                    if op == OperatorKind::Slash {
                        rhs = self.write_reciprocal(right_type, rhs, target);
                        let result = self.next_id_for_type(Some(result_type));
                        let spv_ty = self.get_type_default(result_type);
                        self.write_inst_4(
                            spv_op::VECTOR_TIMES_SCALAR,
                            spv_ty as i32,
                            result as i32,
                            lhs as i32,
                            rhs as i32,
                            target,
                        );
                        return result;
                    } else if op == OperatorKind::Star {
                        let result = self.next_id_for_type(Some(result_type));
                        let spv_ty = self.get_type_default(result_type);
                        self.write_inst_4(
                            spv_op::VECTOR_TIMES_SCALAR,
                            spv_ty as i32,
                            result as i32,
                            lhs as i32,
                            rhs as i32,
                            target,
                        );
                        return result;
                    }
                }
                let args = vec![rhs; lt_cols as usize];
                rhs = self.write_op_composite_construct(left_type, &args, target);
                operand_type = left_type;
            } else if rt_vec && lt_num {
                let res_is_float = self
                    .prog
                    .ty(self.prog.component_type_id(result_type))
                    .is_float();
                if res_is_float && op == OperatorKind::Star {
                    let result = self.next_id_for_type(Some(result_type));
                    let spv_ty = self.get_type_default(result_type);
                    self.write_inst_4(
                        spv_op::VECTOR_TIMES_SCALAR,
                        spv_ty as i32,
                        result as i32,
                        rhs as i32,
                        lhs as i32,
                        target,
                    );
                    return result;
                }
                let args = vec![lhs; rt_cols as usize];
                lhs = self.write_op_composite_construct(right_type, &args, target);
                operand_type = right_type;
            } else if lt_mat {
                if op == OperatorKind::Star {
                    if self.caps.rewrite_matrix_vector_multiply
                        && rt_vec
                        && !self.prog.ty(result_type).high_precision()
                    {
                        return self.write_decomposed_matrix_vector_multiply(
                            left_type, lhs, right_type, rhs, target,
                        );
                    }
                    let spv_op_code = if rt_mat {
                        spv_op::MATRIX_TIMES_MATRIX
                    } else if rt_vec {
                        spv_op::MATRIX_TIMES_VECTOR
                    } else {
                        spv_op::MATRIX_TIMES_SCALAR
                    };
                    let result = self.next_id_for_type(Some(result_type));
                    let spv_ty = self.get_type_default(result_type);
                    self.write_inst_4(
                        spv_op_code,
                        spv_ty as i32,
                        result as i32,
                        lhs as i32,
                        rhs as i32,
                        target,
                    );
                    return result;
                } else {
                    let rhs_mat = self.splat(left_type, rhs, target);
                    return self.write_binary_expr_vals(
                        left_type,
                        lhs,
                        op,
                        left_type,
                        rhs_mat,
                        result_type,
                        target,
                    );
                }
            } else if rt_mat {
                if op == OperatorKind::Star {
                    let result = self.next_id_for_type(Some(result_type));
                    let spv_ty = self.get_type_default(result_type);
                    if lt_vec {
                        self.write_inst_4(
                            spv_op::VECTOR_TIMES_MATRIX,
                            spv_ty as i32,
                            result as i32,
                            lhs as i32,
                            rhs as i32,
                            target,
                        );
                    } else {
                        self.write_inst_4(
                            spv_op::MATRIX_TIMES_SCALAR,
                            spv_ty as i32,
                            result as i32,
                            rhs as i32,
                            lhs as i32,
                            target,
                        );
                    }
                    return result;
                } else {
                    let lhs_mat = self.splat(right_type, lhs, target);
                    return self.write_binary_expr_vals(
                        right_type,
                        lhs_mat,
                        op,
                        right_type,
                        rhs,
                        result_type,
                        target,
                    );
                }
            } else {
                let pos = self.prog.ty(left_type).pos;
                self.error(pos, "unsupported mixed-type expression".to_string());
                return SPV_ID_NA;
            }
        }

        let op_ty = self.prog.ty(operand_type);
        let op_is_mat = op_ty.is_matrix();
        let op_is_struct = op_ty.is_struct();
        let op_is_array = op_ty.is_array();
        let op_is_vec = op_ty.is_vector();
        let op_cols = op_ty.columns;

        match op {
            OperatorKind::EqEq => {
                if op_is_mat {
                    return self.write_matrix_comparison(
                        operand_type,
                        lhs,
                        rhs,
                        spv_op::F_ORD_EQUAL,
                        spv_op::I_EQUAL,
                        spv_op::ALL,
                        spv_op::LOGICAL_AND,
                        target,
                    );
                }
                if op_is_struct {
                    return self.write_struct_comparison(operand_type, lhs, op, rhs, target);
                }
                if op_is_array {
                    return self.write_array_comparison(operand_type, lhs, op, rhs, target);
                }
                let bool_ty = self.prog.builtins.bool_ty;
                let tmp_ty = if op_is_vec {
                    self.prog.to_compound(bool_ty, op_cols)
                } else {
                    result_type
                };
                if lhs == rhs {
                    return self.write_op_constant_true(bool_ty);
                }
                let cmp = self.write_binary_operation(
                    tmp_ty,
                    operand_type,
                    lhs,
                    rhs,
                    false,
                    spv_op::F_ORD_EQUAL,
                    spv_op::I_EQUAL,
                    spv_op::I_EQUAL,
                    spv_op::LOGICAL_EQUAL,
                    target,
                );
                self.fold_to_bool(cmp, operand_type, spv_op::ALL, target)
            }
            OperatorKind::Neq | OperatorKind::LogicalXor => {
                if op == OperatorKind::Neq {
                    if op_is_mat {
                        return self.write_matrix_comparison(
                            operand_type,
                            lhs,
                            rhs,
                            spv_op::F_UNORD_NOT_EQUAL,
                            spv_op::I_NOT_EQUAL,
                            spv_op::ANY,
                            spv_op::LOGICAL_OR,
                            target,
                        );
                    }
                    if op_is_struct {
                        return self.write_struct_comparison(operand_type, lhs, op, rhs, target);
                    }
                    if op_is_array {
                        return self.write_array_comparison(operand_type, lhs, op, rhs, target);
                    }
                }
                let bool_ty = self.prog.builtins.bool_ty;
                let tmp_ty = if op_is_vec {
                    self.prog.to_compound(bool_ty, op_cols)
                } else {
                    result_type
                };
                if lhs == rhs {
                    return self.write_op_constant_false(bool_ty);
                }
                let cmp = self.write_binary_operation(
                    tmp_ty,
                    operand_type,
                    lhs,
                    rhs,
                    false,
                    spv_op::F_UNORD_NOT_EQUAL,
                    spv_op::I_NOT_EQUAL,
                    spv_op::I_NOT_EQUAL,
                    spv_op::LOGICAL_NOT_EQUAL,
                    target,
                );
                self.fold_to_bool(cmp, operand_type, spv_op::ANY, target)
            }
            OperatorKind::Gt => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::F_ORD_GREATER_THAN,
                spv_op::S_GREATER_THAN,
                spv_op::U_GREATER_THAN,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Lt => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::F_ORD_LESS_THAN,
                spv_op::S_LESS_THAN,
                spv_op::U_LESS_THAN,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::GtEq => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::F_ORD_GREATER_THAN_EQUAL,
                spv_op::S_GREATER_THAN_EQUAL,
                spv_op::U_GREATER_THAN_EQUAL,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::LtEq => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::F_ORD_LESS_THAN_EQUAL,
                spv_op::S_LESS_THAN_EQUAL,
                spv_op::U_LESS_THAN_EQUAL,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Plus => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                true,
                spv_op::F_ADD,
                spv_op::I_ADD,
                spv_op::I_ADD,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Minus => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                true,
                spv_op::F_SUB,
                spv_op::I_SUB,
                spv_op::I_SUB,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Star => {
                if self.prog.ty(left_type).is_matrix() && self.prog.ty(right_type).is_matrix() {
                    let result = self.next_id_for_type(Some(result_type));
                    let spv_ty = self.get_type_default(result_type);
                    self.write_inst_4(
                        spv_op::MATRIX_TIMES_MATRIX,
                        spv_ty as i32,
                        result as i32,
                        lhs as i32,
                        rhs as i32,
                        target,
                    );
                    return result;
                }
                self.write_binary_operation(
                    result_type,
                    operand_type,
                    lhs,
                    rhs,
                    false,
                    spv_op::F_MUL,
                    spv_op::I_MUL,
                    spv_op::I_MUL,
                    spv_op::UNDEF,
                    target,
                )
            }
            OperatorKind::Slash => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                true,
                spv_op::F_DIV,
                spv_op::S_DIV,
                spv_op::U_DIV,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Percent => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::F_MOD,
                spv_op::S_MOD,
                spv_op::U_MOD,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Shl => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::UNDEF,
                spv_op::SHIFT_LEFT_LOGICAL,
                spv_op::SHIFT_LEFT_LOGICAL,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::Shr => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::UNDEF,
                spv_op::SHIFT_RIGHT_ARITHMETIC,
                spv_op::SHIFT_RIGHT_LOGICAL,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::BitwiseAnd => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::UNDEF,
                spv_op::BITWISE_AND,
                spv_op::BITWISE_AND,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::BitwiseOr => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::UNDEF,
                spv_op::BITWISE_OR,
                spv_op::BITWISE_OR,
                spv_op::UNDEF,
                target,
            ),
            OperatorKind::BitwiseXor => self.write_binary_operation(
                result_type,
                operand_type,
                lhs,
                rhs,
                false,
                spv_op::UNDEF,
                spv_op::BITWISE_XOR,
                spv_op::BITWISE_XOR,
                spv_op::UNDEF,
                target,
            ),
            _ => {
                self.error(Position::invalid(), "unsupported token".to_string());
                SPV_ID_NA
            }
        }
    }

    fn write_binary_expression(
        &mut self,
        expr_id: ExprId,
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        match op {
            OperatorKind::Eq => {
                let rhs = self.write_expression(right, target);
                let lv = self.get_lvalue(left, target);
                self.lvalue_store(&lv, rhs, target);
                return rhs;
            }
            OperatorKind::LogicalAnd => return self.write_logical_and(left, right, target),
            OperatorKind::LogicalOr => return self.write_logical_or(left, right, target),
            _ => {}
        }

        let (lvalue, lhs) = if op.is_assignment() {
            let lv = self.get_lvalue(left, target);
            let v = self.lvalue_load(&lv, target);
            (Some(lv), v)
        } else {
            (None, self.write_expression(left, target))
        };

        let rhs = self.write_expression(right, target);
        let left_ty = self.prog.expr(left).type_id;
        let right_ty = self.prog.expr(right).type_id;
        let res_ty = self.prog.expr(expr_id).type_id;
        let result = self.write_binary_expr_vals(
            left_ty,
            lhs,
            op.remove_assignment(),
            right_ty,
            rhs,
            res_ty,
            target,
        );
        if let Some(lv) = lvalue {
            self.lvalue_store(&lv, result, target);
        }
        result
    }

    fn write_logical_and(
        &mut self,
        left: ExprId,
        right: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let bool_ty = self.prog.builtins.bool_ty;
        let false_const = self.write_literal_val(0.0, bool_ty);
        let lhs = self.write_expression(left, target);

        let cond_ops = self.get_conditional_op_counts();
        let rhs_label = self.next_id(Precision::Default);
        let end = self.next_id(Precision::Default);
        let lhs_block = self.current_block;
        self.write_inst_2(
            spv_op::SELECTION_MERGE,
            end as i32,
            control_mask::SELECTION_NONE as i32,
            target,
        );
        self.write_inst_3(
            spv_op::BRANCH_CONDITIONAL,
            lhs as i32,
            rhs_label as i32,
            end as i32,
            target,
        );
        self.write_label_straight(
            rhs_label,
            StraightLineLabelType::BranchIsOnPreviousLine,
            target,
        );
        let rhs = self.write_expression(right, target);
        let rhs_block = self.current_block;
        self.write_inst_1(spv_op::BRANCH, end as i32, target);
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        let result = self.next_id(Precision::Default);
        let bool_spv = self.get_type_default(bool_ty);
        self.write_inst_6(
            spv_op::PHI,
            bool_spv as i32,
            result as i32,
            false_const as i32,
            lhs_block as i32,
            rhs as i32,
            rhs_block as i32,
            target,
        );
        result
    }

    fn write_logical_or(
        &mut self,
        left: ExprId,
        right: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let bool_ty = self.prog.builtins.bool_ty;
        let true_const = self.write_literal_val(1.0, bool_ty);
        let lhs = self.write_expression(left, target);

        let cond_ops = self.get_conditional_op_counts();
        let rhs_label = self.next_id(Precision::Default);
        let end = self.next_id(Precision::Default);
        let lhs_block = self.current_block;
        self.write_inst_2(
            spv_op::SELECTION_MERGE,
            end as i32,
            control_mask::SELECTION_NONE as i32,
            target,
        );
        self.write_inst_3(
            spv_op::BRANCH_CONDITIONAL,
            lhs as i32,
            end as i32,
            rhs_label as i32,
            target,
        );
        self.write_label_straight(
            rhs_label,
            StraightLineLabelType::BranchIsOnPreviousLine,
            target,
        );
        let rhs = self.write_expression(right, target);
        let rhs_block = self.current_block;
        self.write_inst_1(spv_op::BRANCH, end as i32, target);
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        let result = self.next_id(Precision::Default);
        let bool_spv = self.get_type_default(bool_ty);
        self.write_inst_6(
            spv_op::PHI,
            bool_spv as i32,
            result as i32,
            true_const as i32,
            lhs_block as i32,
            rhs as i32,
            rhs_block as i32,
            target,
        );
        result
    }

    fn write_ternary_expression(
        &mut self,
        type_id: TypeId,
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let test_id = self.write_expression(test, target);
        let t_ir = self.prog.expr(if_true);
        let f_ir = self.prog.expr(if_false);
        let t_cols = self.prog.ty(t_ir.type_id).columns;
        if t_cols == 1 && t_ir.is_compile_time_constant && f_ir.is_compile_time_constant {
            let result = self.next_id(Precision::Default);
            let true_id = self.write_expression(if_true, target);
            let false_id = self.write_expression(if_false, target);
            let spv_ty = self.get_type_default(type_id);
            self.write_inst_5(
                spv_op::SELECT,
                spv_ty as i32,
                result as i32,
                test_id as i32,
                true_id as i32,
                false_id as i32,
                target,
            );
            return result;
        }

        let cond_ops = self.get_conditional_op_counts();
        let var = self.next_id(Precision::Default);
        let ptr_ty = self.get_pointer_type_default(type_id, StorageClass::Function);
        self.write_inst_3(
            spv_op::VARIABLE,
            ptr_ty as i32,
            var as i32,
            spv_storage_class::FUNCTION as i32,
            &mut Target::Variable,
        );
        let true_label = self.next_id(Precision::Default);
        let false_label = self.next_id(Precision::Default);
        let end = self.next_id(Precision::Default);
        self.write_inst_2(
            spv_op::SELECTION_MERGE,
            end as i32,
            control_mask::SELECTION_NONE as i32,
            target,
        );
        self.write_inst_3(
            spv_op::BRANCH_CONDITIONAL,
            test_id as i32,
            true_label as i32,
            false_label as i32,
            target,
        );
        self.write_label_straight(
            true_label,
            StraightLineLabelType::BranchIsOnPreviousLine,
            target,
        );
        let true_val = self.write_expression(if_true, target);
        self.write_op_store(StorageClass::Function, var, true_val, target);
        self.write_inst_1(spv_op::BRANCH, end as i32, target);
        self.write_label_branching(false_label, BranchingLabelType::BranchIsAbove, cond_ops, target);
        let false_val = self.write_expression(if_false, target);
        self.write_op_store(StorageClass::Function, var, false_val, target);
        self.write_inst_1(spv_op::BRANCH, end as i32, target);
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        let result = self.next_id_for_type(Some(type_id));
        let spv_ty = self.get_type_default(type_id);
        self.write_inst_3(
            spv_op::LOAD,
            spv_ty as i32,
            result as i32,
            var as i32,
            target,
        );
        result
    }

    fn write_prefix_expression(
        &mut self,
        type_id: TypeId,
        op: OperatorKind,
        operand: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        if op == OperatorKind::Minus {
            let neg_op = self.pick_by_type(
                type_id,
                spv_op::F_NEGATE,
                spv_op::S_NEGATE,
                spv_op::S_NEGATE,
                spv_op::UNDEF,
            );
            let expr = self.write_expression(operand, target);
            if self.prog.ty(type_id).is_matrix() {
                return self.write_componentwise_matrix_unary(type_id, expr, neg_op, target);
            }
            let result = self.next_id_for_type(Some(type_id));
            let spv_ty = self.get_type_default(type_id);
            self.write_inst_3(neg_op, spv_ty as i32, result as i32, expr as i32, target);
            return result;
        }
        match op {
            OperatorKind::Plus => self.write_expression(operand, target),
            OperatorKind::PlusPlus => {
                let lv = self.get_lvalue(operand, target);
                let comp = self.prog.component_type_id(type_id);
                let one = self.write_literal_val(1.0, comp);
                let one = self.splat(type_id, one, target);
                let loaded = self.lvalue_load(&lv, target);
                let result = self.write_binary_operation(
                    type_id,
                    type_id,
                    loaded,
                    one,
                    true,
                    spv_op::F_ADD,
                    spv_op::I_ADD,
                    spv_op::I_ADD,
                    spv_op::UNDEF,
                    target,
                );
                self.lvalue_store(&lv, result, target);
                result
            }
            OperatorKind::MinusMinus => {
                let lv = self.get_lvalue(operand, target);
                let comp = self.prog.component_type_id(type_id);
                let one = self.write_literal_val(1.0, comp);
                let one = self.splat(type_id, one, target);
                let loaded = self.lvalue_load(&lv, target);
                let result = self.write_binary_operation(
                    type_id,
                    type_id,
                    loaded,
                    one,
                    true,
                    spv_op::F_SUB,
                    spv_op::I_SUB,
                    spv_op::I_SUB,
                    spv_op::UNDEF,
                    target,
                );
                self.lvalue_store(&lv, result, target);
                result
            }
            OperatorKind::LogicalNot => {
                let result = self.next_id(Precision::Default);
                let spv_ty = self.get_type_default(type_id);
                let val = self.write_expression(operand, target);
                self.write_inst_3(
                    spv_op::LOGICAL_NOT,
                    spv_ty as i32,
                    result as i32,
                    val as i32,
                    target,
                );
                result
            }
            OperatorKind::BitwiseNot => {
                let result = self.next_id(Precision::Default);
                let spv_ty = self.get_type_default(type_id);
                let val = self.write_expression(operand, target);
                self.write_inst_3(spv_op::NOT, spv_ty as i32, result as i32, val as i32, target);
                result
            }
            _ => SPV_ID_NA,
        }
    }

    fn write_postfix_expression(
        &mut self,
        type_id: TypeId,
        op: OperatorKind,
        operand: ExprId,
        target: &mut Target<'_>,
    ) -> SpvId {
        let lv = self.get_lvalue(operand, target);
        let result = self.lvalue_load(&lv, target);
        let comp = self.prog.component_type_id(type_id);
        let one = self.write_literal_val(1.0, comp);
        let one = self.splat(type_id, one, target);
        match op {
            OperatorKind::PlusPlus => {
                let temp = self.write_binary_operation(
                    type_id,
                    type_id,
                    result,
                    one,
                    true,
                    spv_op::F_ADD,
                    spv_op::I_ADD,
                    spv_op::I_ADD,
                    spv_op::UNDEF,
                    target,
                );
                self.lvalue_store(&lv, temp, target);
                result
            }
            OperatorKind::MinusMinus => {
                let temp = self.write_binary_operation(
                    type_id,
                    type_id,
                    result,
                    one,
                    true,
                    spv_op::F_SUB,
                    spv_op::I_SUB,
                    spv_op::I_SUB,
                    spv_op::UNDEF,
                    target,
                );
                self.lvalue_store(&lv, temp, target);
                result
            }
            _ => SPV_ID_NA,
        }
    }

    // ========================================================================
    // Statements & Control Flow
    // ========================================================================

    fn is_vardecl_compile_time_constant(&self, var_id: VarId, value: Option<ExprId>) -> bool {
        let v = self.prog.var(var_id);
        if (v.modifier_flags & modifier_flag::CONST) == 0 {
            return false;
        }
        let ty = self.prog.ty(v.type_id);
        if !(ty.is_scalar() || ty.is_vector()) {
            return false;
        }
        let Some(val_expr) = value else {
            return false;
        };
        let e = self.prog.expr(val_expr);
        e.has_constant_value || e.is_compile_time_constant
    }

    fn write_var_declaration(
        &mut self,
        var_id: VarId,
        value: Option<ExprId>,
        target: &mut Target<'_>,
    ) {
        if self.is_vardecl_compile_time_constant(var_id, value) {
            return;
        }
        let var_ty = self.prog.var(var_id).type_id;
        let var_name = self.prog.var(var_id).name.clone();
        let id = self.next_id_for_type(Some(var_ty));
        self.variable_map.insert(var_id, id);
        let ptr_ty = self.get_pointer_type_default(var_ty, StorageClass::Function);
        self.write_inst_3(
            spv_op::VARIABLE,
            ptr_ty as i32,
            id as i32,
            spv_storage_class::FUNCTION as i32,
            &mut Target::Variable,
        );
        self.write_inst_1_str(spv_op::NAME, id as i32, &var_name, &mut Target::Name);
        if let Some(val_expr) = value {
            let val_id = self.write_expression(val_expr, target);
            self.write_op_store(StorageClass::Function, id, val_id, target);
        }
    }

    fn write_statement(&mut self, stmt_id: StmtId, target: &mut Target<'_>) {
        let node = self.prog.stmt(stmt_id).node.clone();
        match node {
            StmtNode::Nop => {}
            StmtNode::Block { children } => {
                for c in children {
                    self.write_statement(c, target);
                }
            }
            StmtNode::Expression { expr } => {
                self.write_expression(expr, target);
            }
            StmtNode::Return { expr } => {
                if let Some(e) = expr {
                    let val = self.write_expression(e, target);
                    self.write_inst_1(spv_op::RETURN_VALUE, val as i32, target);
                } else {
                    self.write_inst_0(spv_op::RETURN, target);
                }
            }
            StmtNode::VarDeclaration { var, value } => {
                self.write_var_declaration(var, value, target);
            }
            StmtNode::If {
                test,
                if_true,
                if_false,
            } => self.write_if_statement(test, if_true, if_false, target),
            StmtNode::For {
                initializer,
                test,
                next,
                statement,
            } => self.write_for_statement(initializer, test, next, statement, target),
            StmtNode::Do { statement, test } => self.write_do_statement(statement, test, target),
            StmtNode::Switch { value, cases } => self.write_switch_statement(value, &cases, target),
            StmtNode::Break => {
                let bt = *self.break_target.last().unwrap();
                self.write_inst_1(spv_op::BRANCH, bt as i32, target);
            }
            StmtNode::Continue => {
                let ct = *self.continue_target.last().unwrap();
                self.write_inst_1(spv_op::BRANCH, ct as i32, target);
            }
            StmtNode::Discard => {
                self.write_inst_0(spv_op::KILL, target);
            }
        }
    }

    fn write_if_statement(
        &mut self,
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
        target: &mut Target<'_>,
    ) {
        let test_id = self.write_expression(test, target);
        let true_lbl = self.next_id(Precision::Default);
        let false_lbl = self.next_id(Precision::Default);
        let cond_ops = self.get_conditional_op_counts();

        if let Some(else_stmt) = if_false {
            let end = self.next_id(Precision::Default);
            self.write_inst_2(
                spv_op::SELECTION_MERGE,
                end as i32,
                control_mask::SELECTION_NONE as i32,
                target,
            );
            self.write_inst_3(
                spv_op::BRANCH_CONDITIONAL,
                test_id as i32,
                true_lbl as i32,
                false_lbl as i32,
                target,
            );
            self.write_label_straight(
                true_lbl,
                StraightLineLabelType::BranchIsOnPreviousLine,
                target,
            );
            self.write_statement(if_true, target);
            if self.current_block != 0 {
                self.write_inst_1(spv_op::BRANCH, end as i32, target);
            }
            self.write_label_branching(
                false_lbl,
                BranchingLabelType::BranchIsAbove,
                cond_ops,
                target,
            );
            self.write_statement(else_stmt, target);
            if self.current_block != 0 {
                self.write_inst_1(spv_op::BRANCH, end as i32, target);
            }
            self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        } else {
            self.write_inst_2(
                spv_op::SELECTION_MERGE,
                false_lbl as i32,
                control_mask::SELECTION_NONE as i32,
                target,
            );
            self.write_inst_3(
                spv_op::BRANCH_CONDITIONAL,
                test_id as i32,
                true_lbl as i32,
                false_lbl as i32,
                target,
            );
            self.write_label_straight(
                true_lbl,
                StraightLineLabelType::BranchIsOnPreviousLine,
                target,
            );
            self.write_statement(if_true, target);
            if self.current_block != 0 {
                self.write_inst_1(spv_op::BRANCH, false_lbl as i32, target);
            }
            self.write_label_branching(
                false_lbl,
                BranchingLabelType::BranchIsAbove,
                cond_ops,
                target,
            );
        }
    }

    fn write_for_statement(
        &mut self,
        initializer: Option<StmtId>,
        test: Option<ExprId>,
        next_expr: Option<ExprId>,
        statement: StmtId,
        target: &mut Target<'_>,
    ) {
        if let Some(init) = initializer {
            self.write_statement(init, target);
        }
        let cond_ops = self.get_conditional_op_counts();
        let header = self.next_id(Precision::Default);
        let start = self.next_id(Precision::Default);
        let body = self.next_id(Precision::Default);
        let next = self.next_id(Precision::Default);
        self.continue_target.push(next);
        let end = self.next_id(Precision::Default);
        self.break_target.push(end);

        self.write_inst_1(spv_op::BRANCH, header as i32, target);
        self.write_label_branching(header, BranchingLabelType::BranchIsBelow, cond_ops, target);
        self.write_inst_3(
            spv_op::LOOP_MERGE,
            end as i32,
            next as i32,
            control_mask::LOOP_NONE as i32,
            target,
        );
        self.write_inst_1(spv_op::BRANCH, start as i32, target);
        self.write_label_straight(start, StraightLineLabelType::BranchIsOnPreviousLine, target);
        if let Some(t) = test {
            let tid = self.write_expression(t, target);
            self.write_inst_3(
                spv_op::BRANCH_CONDITIONAL,
                tid as i32,
                body as i32,
                end as i32,
                target,
            );
        } else {
            self.write_inst_1(spv_op::BRANCH, body as i32, target);
        }
        self.write_label_straight(body, StraightLineLabelType::BranchIsOnPreviousLine, target);
        self.write_statement(statement, target);
        if self.current_block != 0 {
            self.write_inst_1(spv_op::BRANCH, next as i32, target);
        }
        self.write_label_branching(next, BranchingLabelType::BranchIsAbove, cond_ops, target);
        if let Some(n) = next_expr {
            self.write_expression(n, target);
        }
        self.write_inst_1(spv_op::BRANCH, header as i32, target);
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        self.break_target.pop();
        self.continue_target.pop();
    }

    fn write_do_statement(&mut self, statement: StmtId, test: ExprId, target: &mut Target<'_>) {
        let cond_ops = self.get_conditional_op_counts();
        let header = self.next_id(Precision::Default);
        let start = self.next_id(Precision::Default);
        let next = self.next_id(Precision::Default);
        let continue_target = self.next_id(Precision::Default);
        self.continue_target.push(continue_target);
        let end = self.next_id(Precision::Default);
        self.break_target.push(end);

        self.write_inst_1(spv_op::BRANCH, header as i32, target);
        self.write_label_branching(header, BranchingLabelType::BranchIsBelow, cond_ops, target);
        self.write_inst_3(
            spv_op::LOOP_MERGE,
            end as i32,
            continue_target as i32,
            control_mask::LOOP_NONE as i32,
            target,
        );
        self.write_inst_1(spv_op::BRANCH, start as i32, target);
        self.write_label_straight(start, StraightLineLabelType::BranchIsOnPreviousLine, target);
        self.write_statement(statement, target);
        if self.current_block != 0 {
            self.write_inst_1(spv_op::BRANCH, next as i32, target);
            self.write_label_straight(next, StraightLineLabelType::BranchIsOnPreviousLine, target);
            self.write_inst_1(spv_op::BRANCH, continue_target as i32, target);
        }
        self.write_label_branching(
            continue_target,
            BranchingLabelType::BranchIsAbove,
            cond_ops,
            target,
        );
        let test_id = self.write_expression(test, target);
        self.write_inst_3(
            spv_op::BRANCH_CONDITIONAL,
            test_id as i32,
            header as i32,
            end as i32,
            target,
        );
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        self.break_target.pop();
        self.continue_target.pop();
    }

    fn write_switch_statement(
        &mut self,
        value_expr: ExprId,
        cases: &[crate::types::SwitchCaseIr],
        target: &mut Target<'_>,
    ) {
        let value = self.write_expression(value_expr, target);
        let cond_ops = self.get_conditional_op_counts();
        let mut labels = Vec::with_capacity(cases.len() + 1);
        let end = self.next_id(Precision::Default);
        let mut default_label = end;
        self.break_target.push(end);
        let mut size = 3i32;

        for c in cases {
            let label = self.next_id(Precision::Default);
            labels.push(label);
            if !c.is_default {
                size += 2;
            } else {
                default_label = label;
            }
        }

        let mut case_is_collapsed = vec![false; cases.len()];
        if cases.len() >= 2 {
            for index in (0..=(cases.len() - 2)).rev() {
                if self.prog.stmt(cases[index].stmt).is_empty {
                    case_is_collapsed[index] = true;
                    labels[index] = labels[index + 1];
                }
            }
        }
        labels.push(end);

        self.write_inst_2(
            spv_op::SELECTION_MERGE,
            end as i32,
            control_mask::SELECTION_NONE as i32,
            target,
        );
        self.write_op_code(spv_op::SWITCH, size, target);
        self.push_word(value as i32, target);
        self.push_word(default_label as i32, target);
        for (i, c) in cases.iter().enumerate() {
            if c.is_default {
                continue;
            }
            self.push_word(c.value as i32, target);
            self.push_word(labels[i] as i32, target);
        }
        for (i, c) in cases.iter().enumerate() {
            if case_is_collapsed[i] {
                continue;
            }
            if i == 0 {
                self.write_label_straight(
                    labels[i],
                    StraightLineLabelType::BranchIsOnPreviousLine,
                    target,
                );
            } else {
                self.write_label_branching(
                    labels[i],
                    BranchingLabelType::BranchIsAbove,
                    cond_ops,
                    target,
                );
            }
            self.write_statement(c.stmt, target);
            if self.current_block != 0 {
                self.write_inst_1(spv_op::BRANCH, labels[i + 1] as i32, target);
            }
        }
        self.write_label_branching(end, BranchingLabelType::BranchIsAbove, cond_ops, target);
        self.break_target.pop();
    }

    // ========================================================================
    // Functions, Globals, Interface Blocks, RTFlip, Entrypoint Adapter
    // ========================================================================

    fn write_layout(&mut self, layout: &Layout, target_id: SpvId, pos: Position) {
        let is_push_constant = (layout.flags & layout_flag::PUSH_CONSTANT) != 0;
        if layout.location >= 0 {
            self.write_inst_3(
                spv_op::DECORATE,
                target_id as i32,
                decoration::LOCATION as i32,
                layout.location,
                &mut Target::Decoration,
            );
        }
        if layout.binding >= 0 {
            if is_push_constant {
                self.error(pos, "Can't apply 'binding' to push constants".to_string());
            } else {
                self.write_inst_3(
                    spv_op::DECORATE,
                    target_id as i32,
                    decoration::BINDING as i32,
                    layout.binding,
                    &mut Target::Decoration,
                );
            }
        }
        if layout.index >= 0 {
            self.write_inst_3(
                spv_op::DECORATE,
                target_id as i32,
                decoration::INDEX as i32,
                layout.index,
                &mut Target::Decoration,
            );
        }
        if layout.set >= 0 {
            if is_push_constant {
                self.error(pos, "Can't apply 'set' to push constants".to_string());
            } else {
                self.write_inst_3(
                    spv_op::DECORATE,
                    target_id as i32,
                    decoration::DESCRIPTOR_SET as i32,
                    layout.set,
                    &mut Target::Decoration,
                );
            }
        }
        if layout.input_attachment_index >= 0 {
            self.write_inst_3(
                spv_op::DECORATE,
                target_id as i32,
                decoration::INPUT_ATTACHMENT_INDEX as i32,
                layout.input_attachment_index,
                &mut Target::Decoration,
            );
            self.add_capability(capability::INPUT_ATTACHMENT);
        }
        if layout.builtin >= 0
            && layout.builtin != builtin_id::SK_FRAGCOLOR
            && layout.builtin != builtin_id::SK_SECONDARYFRAGCOLOR
        {
            self.write_inst_3(
                spv_op::DECORATE,
                target_id as i32,
                decoration::BUILT_IN as i32,
                layout.builtin,
                &mut Target::Decoration,
            );
            if builtin_id::is_subgroup_builtin(layout.builtin) {
                self.add_capability(capability::GROUP_NON_UNIFORM);
            }
        }
    }

    fn write_field_layout(&mut self, layout: &Layout, target_id: SpvId, member: i32) {
        if layout.location >= 0 {
            self.write_inst_4(
                spv_op::MEMBER_DECORATE,
                target_id as i32,
                member,
                decoration::LOCATION as i32,
                layout.location,
                &mut Target::Decoration,
            );
        }
        if layout.index >= 0 {
            self.write_inst_4(
                spv_op::MEMBER_DECORATE,
                target_id as i32,
                member,
                decoration::INDEX as i32,
                layout.index,
                &mut Target::Decoration,
            );
        }
        if layout.input_attachment_index >= 0 {
            // Exact parity with SkSLSPIRVCodeGenerator.cpp line 4968 (uses SpvOpDecorate).
            self.write_inst_4(
                spv_op::DECORATE,
                target_id as i32,
                member,
                decoration::INPUT_ATTACHMENT_INDEX as i32,
                layout.input_attachment_index,
                &mut Target::Decoration,
            );
        }
        if layout.builtin >= 0 {
            self.write_inst_4(
                spv_op::MEMBER_DECORATE,
                target_id as i32,
                member,
                decoration::BUILT_IN as i32,
                layout.builtin,
                &mut Target::Decoration,
            );
        }
    }

    fn synthesize_texture_and_sampler(&mut self, combined_var: VarId) -> (VarId, VarId) {
        if let Some(&pair) = self.synthesized_sampler_map.get(&combined_var) {
            return pair;
        }
        let v = self.prog.var(combined_var).clone();
        let tex_ty = self.prog.ty(v.type_id).texture_type;
        let sampler_ty = self.prog.builtins.sampler_ty;

        let mut tex_layout = v.layout;
        tex_layout.binding = tex_layout.texture;
        let tex_name = format!("{}_texture", v.name);
        let tex_var = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: tex_name,
            layout: tex_layout,
            type_id: tex_ty,
            modifier_flags: v.modifier_flags,
            storage: VariableStorage::Global,
            is_builtin: false,
        });

        let mut samp_layout = v.layout;
        samp_layout.binding = samp_layout.sampler;
        samp_layout.flags &= !layout_flag::ALL_PIXEL_FORMATS;
        let samp_name = format!("{}_sampler", v.name);
        let samp_var = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: samp_name,
            layout: samp_layout,
            type_id: sampler_ty,
            modifier_flags: v.modifier_flags,
            storage: VariableStorage::Global,
            is_builtin: false,
        });

        self.synthesized_sampler_map
            .insert(combined_var, (tex_var, samp_var));
        (tex_var, samp_var)
    }

    fn write_function_start(&mut self, func_id: FuncId, target: &mut Target<'_>) {
        let result = self.function_map[&(func_id, self.active_specialization_index)];
        let ret_ty = self.prog.func(func_id).return_type;
        let ret_spv = self.get_type_default(ret_ty);
        let fn_spv = self.get_function_type(func_id);
        self.write_inst_4(
            spv_op::FUNCTION,
            ret_spv as i32,
            result as i32,
            control_mask::FUNCTION_NONE as i32,
            fn_spv as i32,
            target,
        );

        let mut mangled_name = self.prog.func(func_id).mangled_name.clone();
        if self.active_specialization_index != UNSPECIALIZED {
            if let Some(specs) = self.prog.specialization_map.get(&func_id) {
                let spec = &specs[self.active_specialization_index as usize];
                for m in &spec.mappings {
                    let sanitized: String = m
                        .expr_description
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    mangled_name.push('_');
                    mangled_name.push_str(&sanitized);
                }
            }
        }
        self.write_inst_1_str(spv_op::NAME, result as i32, &mangled_name, &mut Target::Name);

        let params = self.prog.func(func_id).params.clone();
        for pvar in params {
            let mut specialized_var: Option<VarId> = None;
            if let Some(ref active) = self.active_specialization {
                if let Some(&spec_expr) = active.get(&pvar) {
                    match self.prog.expr(spec_expr).node {
                        ExprNode::FieldAccess { .. } => continue,
                        ExprNode::VariableReference { var, .. } => {
                            specialized_var = Some(var);
                        }
                        _ => {}
                    }
                }
            }

            let ptype_id = self.prog.var(pvar).type_id;
            let playout = self.prog.var(pvar).layout;
            if self.use_texture_sampler_pairs && self.prog.ty(ptype_id).is_sampler() {
                let (tex_var, samp_var) = self.synthesize_texture_and_sampler(pvar);
                let tex_id = self.next_id_for_type(Some(ptype_id));
                self.variable_map.insert(tex_var, tex_id);
                let tex_ty_id = self.prog.var(tex_var).type_id;
                let tex_layout = self.prog.var(tex_var).layout;
                let tex_spv_ty = self.get_function_parameter_type(tex_ty_id, &tex_layout);
                self.write_inst_2(
                    spv_op::FUNCTION_PARAMETER,
                    tex_spv_ty as i32,
                    tex_id as i32,
                    target,
                );

                if let Some(spec_v) = specialized_var {
                    let (_, spec_samp_var) = self.synthesized_sampler_map[&spec_v];
                    let uniform_id = self.variable_map[&spec_samp_var];
                    self.variable_map.insert(samp_var, uniform_id);
                } else {
                    let samp_id = self.next_id_for_type(Some(ptype_id));
                    self.variable_map.insert(samp_var, samp_id);
                    let samp_ty_id = self.prog.var(samp_var).type_id;
                    let def_layout = Layout::default();
                    let samp_spv_ty = self.get_function_parameter_type(samp_ty_id, &def_layout);
                    self.write_inst_2(
                        spv_op::FUNCTION_PARAMETER,
                        samp_spv_ty as i32,
                        samp_id as i32,
                        target,
                    );
                }
            } else if let Some(spec_v) = specialized_var {
                let uniform_id = self.variable_map[&spec_v];
                self.variable_map.insert(pvar, uniform_id);
            } else {
                let id = self.next_id_for_type(Some(ptype_id));
                self.variable_map.insert(pvar, id);
                let spv_ty = self.get_function_parameter_type(ptype_id, &playout);
                self.write_inst_2(spv_op::FUNCTION_PARAMETER, spv_ty as i32, id as i32, target);
            }
        }
    }

    fn write_function(&mut self, func_id: FuncId, body_stmt: StmtId, out: &mut SpirvBlob) {
        if let Some(specs) = self.prog.specialization_map.get(&func_id).cloned() {
            for (i, spec) in specs.into_iter().enumerate() {
                let map: FxHashMap<VarId, ExprId> = spec
                    .mappings
                    .into_iter()
                    .map(|m| (m.param_var, m.expr_id))
                    .collect();
                self.write_function_instantiation(func_id, body_stmt, i as i32, Some(map), out);
            }
        } else {
            self.write_function_instantiation(func_id, body_stmt, UNSPECIALIZED, None, out);
        }
    }

    fn write_function_instantiation(
        &mut self,
        func_id: FuncId,
        body_stmt: StmtId,
        spec_index: i32,
        spec_params: Option<FxHashMap<VarId, ExprId>>,
        out: &mut SpirvBlob,
    ) {
        let cond_ops = self.get_conditional_op_counts();
        self.variable_buffer.clear();
        self.active_specialization = spec_params;
        self.active_specialization_index = spec_index;

        let mut target = Target::External(out);
        self.write_function_start(func_id, &mut target);
        self.current_block = 0;
        let entry_lbl = self.next_id(Precision::Default);
        self.write_label_straight(entry_lbl, StraightLineLabelType::BranchlessBlock, &mut target);

        let mut body_buffer = SpirvBlob::new();
        {
            let mut body_target = Target::External(&mut body_buffer);
            self.write_statement(body_stmt, &mut body_target);
        }

        self.active_specialization = None;
        self.active_specialization_index = UNSPECIALIZED;

        out.extend_from_slice(&self.variable_buffer);
        if self.prog.func(func_id).is_main {
            out.extend_from_slice(&self.global_initializers_buffer);
        }
        out.extend_from_slice(&body_buffer);

        let mut target = Target::External(out);
        if self.current_block != 0 {
            if self.prog.ty(self.prog.func(func_id).return_type).is_void() {
                self.write_inst_0(spv_op::RETURN, &mut target);
            } else {
                self.write_inst_0(spv_op::UNREACHABLE, &mut target);
            }
        }
        self.write_inst_0(spv_op::FUNCTION_END, &mut target);
        self.prune_conditional_ops(cond_ops);
    }

    fn write_interface_block(&mut self, intf_var: VarId, append_rt_flip: bool) -> SpvId {
        let memory_layout = self.memory_layout_for_variable(intf_var);
        // IMPORTANT: C++ allocates `result = nextId(nullptr)` BEFORE isSupported and RTFlip checks!
        let mut result = self.next_id(Precision::Default);
        let type_id = self.prog.var(intf_var).type_id;
        if !memory_layout.is_supported(self.prog, type_id) {
            let pos = self.prog.ty(type_id).pos;
            let dname = self.prog.ty(type_id).display_name.clone();
            self.error(pos, format!("type '{}' is not permitted here", dname));
            return self.next_id(Precision::Default);
        }

        let sc =
            get_storage_class_for_global_variable(self.prog, intf_var, StorageClass::Function);
        if self.settings.rt_flip_uniform != 0
            && append_rt_flip
            && !self.wrote_rt_flip
            && self.prog.ty(type_id).is_struct()
        {
            let orig_ty = self.prog.ty(type_id).clone();
            let mut fields = orig_ty.fields;
            let mut rt_layout = Layout::default();
            rt_layout.offset = self.settings.rt_flip_offset;
            fields.push(FieldIr {
                pos: Position::invalid(),
                name: SKSL_RTFLIP_NAME.to_string(),
                layout: rt_layout,
                modifier_flags: modifier_flag::NONE,
                type_id: self.prog.builtins.float2_ty,
            });
            let rt_field_idx = (fields.len() - 1) as i32;
            let new_struct_ty_id = self.prog.types.len() as TypeId;
            self.prog.types.push(TypeIr {
                pos: orig_ty.pos,
                name: orig_ty.name,
                display_name: orig_ty.display_name,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                bit_width: 0,
                dimensions: spv_dim::DIM_MAX,
                type_kind: TypeKind::Struct,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                is_depth: false,
                is_arrayed_texture: false,
                is_multisampled: false,
                fields,
            });
            let orig_var = self.prog.var(intf_var).clone();
            let modified_var = self.push_synthetic_var(VarIr {
                pos: orig_var.pos,
                name: orig_var.name,
                layout: orig_var.layout,
                type_id: new_struct_ty_id,
                modifier_flags: orig_var.modifier_flags,
                storage: orig_var.storage,
                is_builtin: orig_var.is_builtin,
            });
            result = self.write_interface_block(modified_var, false);
            self.rt_flip_field = Some((modified_var, rt_field_idx));
            self.variable_map.insert(intf_var, result);
            self.wrote_rt_flip = true;
            return result;
        }

        let def_layout = Layout::default();
        let spv_type_id = self.get_type(type_id, &def_layout, memory_layout, Some(sc));
        let var_layout = self.prog.var(intf_var).layout;
        let var_flags = self.prog.var(intf_var).modifier_flags;
        let var_pos = self.prog.var(intf_var).pos;

        if var_layout.builtin == -1 {
            let is_ssbo = (var_flags & modifier_flag::BUFFER) != 0;
            self.write_inst_2(
                spv_op::DECORATE,
                spv_type_id as i32,
                if is_ssbo {
                    decoration::BUFFER_BLOCK
                } else {
                    decoration::BLOCK
                } as i32,
                &mut Target::Decoration,
            );
        }
        let ptr_type = self.next_id(Precision::Default);
        self.write_inst_3(
            spv_op::TYPE_POINTER,
            ptr_type as i32,
            sc.to_spv() as i32,
            spv_type_id as i32,
            &mut Target::Constant,
        );
        self.write_inst_3(
            spv_op::VARIABLE,
            ptr_type as i32,
            result as i32,
            sc.to_spv() as i32,
            &mut Target::Constant,
        );
        let mut layout = var_layout;
        if matches!(sc, StorageClass::Uniform | StorageClass::StorageBuffer) && layout.set < 0 {
            layout.set = self.settings.default_uniform_set;
        }
        self.write_layout(&layout, result, var_pos);
        self.variable_map.insert(intf_var, result);
        result
    }

    fn write_global_var_declaration(&mut self, kind: ProgramKind, decl_stmt: StmtId) -> bool {
        let StmtNode::VarDeclaration { var, value } = self.prog.stmt(decl_stmt).node else {
            return true;
        };
        let backend_flags = self.prog.var(var).layout.flags & layout_flag::ALL_BACKENDS;
        let permitted = layout_flag::VULKAN | layout_flag::WEBGPU | layout_flag::DIRECT3D;
        if (backend_flags & !permitted) != 0 {
            let pos = self.prog.var(var).pos;
            self.error(pos, "incompatible backend flag in SPIR-V codegen".to_string());
            return false;
        }

        if self.is_vardecl_compile_time_constant(var, value) {
            return true;
        }

        let sc = get_storage_class_for_global_variable(self.prog, var, StorageClass::Private);
        if matches!(sc, StorageClass::Uniform | StorageClass::StorageBuffer) {
            self.top_level_uniforms.push(var);
            return true;
        }

        let var_ty = self.prog.var(var).type_id;
        if self.use_texture_sampler_pairs && self.prog.ty(var_ty).is_sampler() {
            let l = self.prog.var(var).layout;
            if l.texture == -1 || l.sampler == -1 {
                let pos = self.prog.var(var).pos;
                self.error(
                    pos,
                    "selected backend requires separate texture and sampler indices".to_string(),
                );
                return false;
            }
            let (tex_var, samp_var) = self.synthesize_texture_and_sampler(var);
            self.write_global_var(kind, sc, tex_var);
            self.write_global_var(kind, sc, samp_var);
            return true;
        }

        let id = self.write_global_var(kind, sc, var);
        if id != SPV_ID_NA {
            if let Some(val_expr) = value {
                self.current_block = SPV_ID_NA;
                let val_id = self.write_expression(val_expr, &mut Target::GlobalInit);
                self.write_op_store(sc, id, val_id, &mut Target::GlobalInit);
                self.current_block = 0;
            }
        }
        true
    }

    fn write_global_var(
        &mut self,
        kind: ProgramKind,
        sc: StorageClass,
        var_id: VarId,
    ) -> SpvId {
        let mut layout = self.prog.var(var_id).layout;
        let flags = self.prog.var(var_id).modifier_flags;
        let var_name = self.prog.var(var_id).name.clone();
        let var_pos = self.prog.var(var_id).pos;
        let mut type_id = self.prog.var(var_id).type_id;

        match layout.builtin {
            builtin_id::SK_FRAGCOLOR | builtin_id::SK_SECONDARYFRAGCOLOR => {
                if !kind.is_fragment() {
                    return SPV_ID_NA;
                }
            }
            builtin_id::SK_SAMPLEMASKIN | builtin_id::SK_SAMPLEMASK => {
                let elem_bw = self.prog.ty(type_id).bit_width;
                let elem_name = self.prog.ty(type_id).display_name.clone();
                let arr_name = format!("{}[1]", elem_name);
                let arr_id = self.prog.types.len() as TypeId;
                self.prog.types.push(TypeIr {
                    pos: Position::invalid(),
                    name: arr_name.clone(),
                    display_name: arr_name,
                    resolved_type: INVALID_ID,
                    component_type: type_id,
                    texture_type: INVALID_ID,
                    columns: 1,
                    rows: 1,
                    bit_width: elem_bw,
                    dimensions: spv_dim::DIM_MAX,
                    type_kind: TypeKind::Array,
                    number_kind: NumberKind::Nonnumeric,
                    texture_access: TextureAccess::Sample,
                    is_depth: false,
                    is_arrayed_texture: false,
                    is_multisampled: false,
                    fields: Vec::new(),
                });
                type_id = arr_id;
                layout.builtin = spv_builtin::SAMPLE_MASK;
            }
            _ => {}
        }

        let t = self.prog.ty(type_id);
        let is_input_attachment =
            t.type_kind == TypeKind::Texture && t.dimensions == spv_dim::DIM_SUBPASS_DATA;

        let id = if is_input_attachment {
            reserved_id::VARIABLE_IMAGE_SUBPASS_DATA
        } else {
            self.next_id_for_type(Some(type_id))
        };
        self.variable_map.insert(var_id, id);

        if layout.set < 0 && sc == StorageClass::UniformConstant {
            layout.set = self.settings.default_uniform_set;
        }

        let t = self.prog.ty(type_id);
        let spv_type_id =
            if t.type_kind == TypeKind::Scalar && t.is_signed() && sc == StorageClass::Input {
                reserved_id::TYPE_POINTER_INPUT_INT
            } else {
                let ml = self.memory_layout_for_storage_class(sc);
                self.get_pointer_type(type_id, &layout, ml, sc)
            };

        self.write_inst_3(
            spv_op::VARIABLE,
            spv_type_id as i32,
            id as i32,
            sc.to_spv() as i32,
            &mut Target::Constant,
        );
        self.write_inst_1_str(spv_op::NAME, id as i32, &var_name, &mut Target::Name);
        self.write_layout(&layout, id, var_pos);
        if (flags & modifier_flag::FLAT) != 0 {
            self.write_inst_2(
                spv_op::DECORATE,
                id as i32,
                decoration::FLAT as i32,
                &mut Target::Decoration,
            );
        }
        if (flags & modifier_flag::NO_PERSPECTIVE) != 0 {
            self.write_inst_2(
                spv_op::DECORATE,
                id as i32,
                decoration::NO_PERSPECTIVE as i32,
                &mut Target::Decoration,
            );
        }
        if (flags & modifier_flag::WRITE_ONLY) != 0 {
            self.write_inst_2(
                spv_op::DECORATE,
                id as i32,
                decoration::NON_READABLE as i32,
                &mut Target::Decoration,
            );
        } else if (flags & modifier_flag::READ_ONLY) != 0 {
            self.write_inst_2(
                spv_op::DECORATE,
                id as i32,
                decoration::NON_WRITABLE as i32,
                &mut Target::Decoration,
            );
        }
        id
    }

    fn write_uniform_buffer(&mut self) {
        const UBO_NAME: &str = "_UniformBuffer";
        let top_vars = self.top_level_uniforms.clone();
        let mut fields = Vec::with_capacity(top_vars.len());
        for var_id in top_vars {
            let idx = fields.len() as i32;
            self.top_level_uniform_map.insert(var_id, idx);
            let v = self.prog.var(var_id);
            fields.push(FieldIr {
                pos: v.pos,
                name: v.name.clone(),
                layout: v.layout,
                modifier_flags: v.modifier_flags & !modifier_flag::UNIFORM,
                type_id: v.type_id,
            });
        }
        let struct_ty_id = self.prog.types.len() as TypeId;
        self.prog.types.push(TypeIr {
            pos: Position::invalid(),
            name: UBO_NAME.to_string(),
            display_name: UBO_NAME.to_string(),
            resolved_type: INVALID_ID,
            component_type: INVALID_ID,
            texture_type: INVALID_ID,
            columns: 1,
            rows: 1,
            bit_width: 0,
            dimensions: spv_dim::DIM_MAX,
            type_kind: TypeKind::Struct,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            is_depth: false,
            is_arrayed_texture: false,
            is_multisampled: false,
            fields,
        });
        let mut layout = Layout::default();
        layout.binding = self.settings.default_uniform_binding;
        layout.set = self.settings.default_uniform_set;
        let inner_var = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: UBO_NAME.to_string(),
            layout,
            type_id: struct_ty_id,
            modifier_flags: modifier_flag::UNIFORM,
            storage: VariableStorage::Global,
            is_builtin: false,
        });
        self.uniform_buffer_id = self.write_interface_block(inner_var, true);
    }

    fn add_rt_flip_uniform(&mut self, pos: Position) {
        if self.wrote_rt_flip {
            return;
        }
        self.wrote_rt_flip = true;
        if self.settings.rt_flip_offset < 0 {
            self.error(pos, "RTFlipOffset is negative".to_string());
        }
        let mut field_layout = Layout::default();
        field_layout.offset = self.settings.rt_flip_offset;
        let fields = vec![FieldIr {
            pos,
            name: SKSL_RTFLIP_NAME.to_string(),
            layout: field_layout,
            modifier_flags: modifier_flag::NONE,
            type_id: self.prog.builtins.float2_ty,
        }];
        let name = "sksl_synthetic_uniforms";
        let struct_ty_id = self.prog.types.len() as TypeId;
        self.prog.types.push(TypeIr {
            pos: Position::invalid(),
            name: name.to_string(),
            display_name: name.to_string(),
            resolved_type: INVALID_ID,
            component_type: INVALID_ID,
            texture_type: INVALID_ID,
            columns: 1,
            rows: 1,
            bit_width: 0,
            dimensions: spv_dim::DIM_MAX,
            type_kind: TypeKind::Struct,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            is_depth: false,
            is_arrayed_texture: false,
            is_multisampled: false,
            fields,
        });

        let use_push = self.settings.use_vulkan_push_constants_for_ganesh_rt_adjust;
        let mut binding = -1;
        let mut set = -1;
        if !use_push {
            binding = self.settings.rt_flip_binding;
            if binding == -1 {
                self.error(pos, "layout(binding=...) is required in SPIR-V".to_string());
            }
            set = self.settings.rt_flip_set;
            if set == -1 {
                self.error(pos, "layout(set=...) is required in SPIR-V".to_string());
            }
        }
        let mut layout = Layout::default();
        layout.flags = if use_push {
            layout_flag::PUSH_CONSTANT
        } else {
            layout_flag::NONE
        };
        layout.binding = binding;
        layout.set = set;

        let intf_var = self.push_synthetic_var(VarIr {
            pos: Position::invalid(),
            name: name.to_string(),
            layout,
            type_id: struct_ty_id,
            modifier_flags: modifier_flag::UNIFORM,
            storage: VariableStorage::Global,
            is_builtin: false,
        });
        self.rt_flip_field = Some((intf_var, 0));
        self.write_interface_block(intf_var, false);
    }

    fn write_entrypoint_adapter(&mut self, main_func_id: FuncId) -> Option<(FuncId, StmtId)> {
        let sk_frag_color_var = self.prog.builtin_frag_color_var?;
        let frag_color_ty = self.prog.var(sk_frag_color_var).type_id;
        let main_ret_ty = self.prog.func(main_func_id).return_type;
        let main_pos = self.prog.func(main_func_id).pos;
        if !self.prog.types_match_exact(main_ret_ty, frag_color_ty) {
            let d = self.prog.ty(main_ret_ty).display_name.clone();
            self.error(
                main_pos,
                format!("SPIR-V does not support returning '{}' from main()", d),
            );
            return None;
        }
        let main_params = self.prog.func(main_func_id).params.clone();
        let mut call_args = Vec::new();
        if main_params.len() == 1 {
            let p0_ty = self.prog.var(main_params[0]).type_id;
            let float2_ty = self.prog.builtins.float2_ty;
            if !self.prog.types_match_exact(p0_ty, float2_ty) {
                let d = self.prog.ty(p0_ty).display_name.clone();
                self.error(
                    main_pos,
                    format!("SPIR-V does not support parameter of type '{}' to main()", d),
                );
                return None;
            }
            let float_ty = self.prog.builtins.float_ty;
            let z0 = self.push_synthetic_expr(ExprIr {
                pos: Position::invalid(),
                type_id: float_ty,
                is_compile_time_constant: true,
                has_constant_value: true,
                has_const_int: false,
                const_int_value: 0,
                node: ExprNode::Literal { value: 0.0 },
            });
            let z1 = self.push_synthetic_expr(ExprIr {
                pos: Position::invalid(),
                type_id: float_ty,
                is_compile_time_constant: true,
                has_constant_value: true,
                has_const_int: false,
                const_int_value: 0,
                node: ExprNode::Literal { value: 0.0 },
            });
            let vec0 = self.push_synthetic_expr(ExprIr {
                pos: Position::invalid(),
                type_id: float2_ty,
                is_compile_time_constant: true,
                has_constant_value: false,
                has_const_int: false,
                const_int_value: 0,
                node: ExprNode::ConstructorCompound { args: vec![z0, z1] },
            });
            call_args.push(vec0);
        }

        let call_expr = self.push_synthetic_expr(ExprIr {
            pos: Position::invalid(),
            type_id: main_ret_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::FunctionCall {
                func: main_func_id,
                args: call_args,
            },
        });
        let frag_ref = self.make_var_ref_expr(sk_frag_color_var);
        let assign_expr = self.push_synthetic_expr(ExprIr {
            pos: Position::invalid(),
            type_id: main_ret_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::Eq,
                left: frag_ref,
                right: call_expr,
            },
        });
        let expr_stmt_id = self.prog.stmts.len() as StmtId;
        self.prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: assign_expr },
        });
        let block_stmt_id = self.prog.stmts.len() as StmtId;
        self.prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![expr_stmt_id],
            },
        });

        let adapter_func_id = self.prog.funcs.len() as FuncId;
        self.prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "_entrypoint".to_string(),
            mangled_name: "_entrypoint_v".to_string(),
            description: "void _entrypoint()".to_string(),
            return_type: self.prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            has_definition: true,
        });
        Some((adapter_func_id, block_stmt_id))
    }

    fn write_capabilities(&mut self, target: &mut Target<'_>) {
        let caps: Vec<u32> = self.capabilities.iter().collect();
        for cap in caps {
            if cap != capability::SHADER {
                self.write_inst_1(spv_op::CAPABILITY, cap as i32, target);
            }
        }
        self.write_inst_1(spv_op::CAPABILITY, capability::SHADER as i32, target);
    }

    fn write_instructions(&mut self, out: &mut SpirvBlob) {
        // Pre-declare reserved types.
        self.write_cached_instruction(
            spv_op::TYPE_INT,
            &[
                Word::reserved_result(reserved_id::TYPE_INT),
                Word::number(32),
                Word::number(1),
            ],
            &mut Target::Constant,
        );
        self.write_cached_instruction(
            spv_op::TYPE_POINTER,
            &[
                Word::reserved_result(reserved_id::TYPE_POINTER_INPUT_INT),
                Word::number(spv_storage_class::INPUT as i32),
                Word::spv_id(reserved_id::TYPE_INT),
            ],
            &mut Target::Constant,
        );

        self.glsl_extended_instructions = self.next_id(Precision::Default);
        let mut body = SpirvBlob::with_capacity(1024);

        let kind = ProgramKind::from_i8(self.settings.kind).unwrap_or(ProgramKind::Fragment);

        // Initial pass over program elements.
        let mut main_func: Option<FuncId> = None;
        let mut local_size_x = 1i32;
        let mut local_size_y = 1i32;
        let mut local_size_z = 1i32;
        let mut combined_sampler_pos = Position::invalid();
        let mut separate_sampler_pos = Position::invalid();

        let num_elements = self.prog.elements.len();
        for idx in 0..num_elements {
            let elem = self.prog.elements[idx].clone();
            match elem {
                ProgramElementIr::Function { func, .. } => {
                    let ret_ty = self.prog.func(func).return_type;
                    let is_main = self.prog.func(func).is_main;
                    if let Some(specs_len) =
                        self.prog.specialization_map.get(&func).map(|v| v.len())
                    {
                        for i in 0..specs_len {
                            let id = self.next_id_for_type(Some(ret_ty));
                            self.function_map.insert((func, i as i32), id);
                        }
                    } else {
                        let id = self.next_id_for_type(Some(ret_ty));
                        self.function_map.insert((func, UNSPECIALIZED), id);
                    }
                    if is_main {
                        main_func = Some(func);
                    }
                }
                ProgramElementIr::GlobalVar { pos, var_decl } => {
                    if let StmtNode::VarDeclaration { var, .. } = self.prog.stmt(var_decl).node {
                        let v = self.prog.var(var);
                        if self.prog.ty(v.type_id).is_sampler() {
                            if (v.layout.flags & layout_flag::VULKAN) != 0 {
                                combined_sampler_pos = pos;
                            }
                            if (v.layout.flags & (layout_flag::WEBGPU | layout_flag::DIRECT3D)) != 0
                            {
                                separate_sampler_pos = pos;
                            }
                        }
                    }
                }
                ProgramElementIr::Modifiers { layout } => {
                    if kind.is_compute() {
                        if layout.local_size_x >= 0 {
                            local_size_x = layout.local_size_x;
                        }
                        if layout.local_size_y >= 0 {
                            local_size_y = layout.local_size_y;
                        }
                        if layout.local_size_z >= 0 {
                            local_size_z = layout.local_size_z;
                        }
                    }
                }
                _ => {}
            }
        }

        let Some(mut main_id) = main_func else {
            self.error(
                Position::invalid(),
                "program does not contain a main() function".to_string(),
            );
            return;
        };

        if combined_sampler_pos.is_valid() && separate_sampler_pos.is_valid() {
            self.error(
                Position::invalid(),
                "programs cannot contain a mixture of sampler types".to_string(),
            );
            self.error(combined_sampler_pos, "combined sampler found here:".to_string());
            self.error(separate_sampler_pos, "separate sampler found here:".to_string());
            return;
        }
        self.use_texture_sampler_pairs = separate_sampler_pos.is_valid();

        // Emit interface blocks.
        let mut interface_vars = BTreeSet::<SpvId>::new();
        for idx in 0..num_elements {
            if let ProgramElementIr::InterfaceBlock { var, .. } = self.prog.elements[idx] {
                let id = self.write_interface_block(var, true);
                let v = self.prog.var(var);
                if (v.modifier_flags & (modifier_flag::IN | modifier_flag::OUT)) != 0
                    && v.layout.builtin == -1
                {
                    interface_vars.insert(id);
                }
            }
        }

        // Track missing sk_Clockwise for MustDeclareFragmentFrontFacing.
        let mut missing_clockwise_decl = if self.caps.must_declare_fragment_front_facing {
            self.prog.builtin_clockwise_decl
        } else {
            None
        };
        let clockwise_var = missing_clockwise_decl.and_then(|s| match self.prog.stmt(s).node {
            StmtNode::VarDeclaration { var, .. } => Some(var),
            _ => None,
        });

        // Emit global variable declarations.
        for idx in 0..num_elements {
            if let ProgramElementIr::GlobalVar { var_decl, .. } = self.prog.elements[idx] {
                if !self.write_global_var_declaration(kind, var_decl) {
                    return;
                }
                if let (Some(cw_var), StmtNode::VarDeclaration { var, .. }) =
                    (clockwise_var, &self.prog.stmt(var_decl).node)
                {
                    if cw_var == *var {
                        missing_clockwise_decl = None;
                    }
                }
            }
        }

        if let Some(cw_decl) = missing_clockwise_decl {
            if !self.write_global_var_declaration(kind, cw_decl) {
                return;
            }
        }

        if !self.top_level_uniforms.is_empty() {
            self.write_uniform_buffer();
        }

        // If main() returns half4, synthesize _entrypoint adapter.
        let main_ret_ty = self.prog.func(main_id).return_type;
        if self.prog.types_match_exact(main_ret_ty, self.prog.builtins.half4_ty) {
            if let Some((adapter_func_id, adapter_body)) = self.write_entrypoint_adapter(main_id) {
                let id = self.next_id(Precision::Default);
                self.function_map.insert((adapter_func_id, UNSPECIALIZED), id);
                self.write_function(adapter_func_id, adapter_body, &mut body);
                main_id = adapter_func_id;
            }
        }

        // Emit all functions.
        for idx in 0..num_elements {
            if let ProgramElementIr::Function {
                func,
                body: fn_body,
            } = self.prog.elements[idx]
            {
                self.write_function(func, fn_body, &mut body);
            }
        }

        // Add global in/out variables to interface_vars.
        for (&var_id, &spv_id) in &self.variable_map {
            let v = self.prog.var(var_id);
            if v.storage == VariableStorage::Global
                && (v.modifier_flags & (modifier_flag::IN | modifier_flag::OUT)) != 0
            {
                interface_vars.insert(spv_id);
            }
        }

        let mut out_target = Target::External(out);
        self.write_capabilities(&mut out_target);

        let maximally_reconverges = kind.is_compute() && self.caps.subgroup_maximal_reconvergence;
        if maximally_reconverges {
            self.write_inst_str(
                spv_op::EXTENSION,
                "SPV_KHR_maximal_reconvergence",
                &mut out_target,
            );
        }
        let glsl_ext = self.glsl_extended_instructions;
        self.write_inst_1_str(
            spv_op::EXT_INST_IMPORT,
            glsl_ext as i32,
            "GLSL.std.450",
            &mut out_target,
        );
        self.write_inst_2(
            spv_op::MEMORY_MODEL,
            addressing_model::LOGICAL as i32,
            memory_model::GLSL450 as i32,
            &mut out_target,
        );

        let main_name = self.prog.func(main_id).name.clone();
        let entry_point = self.function_map[&(main_id, UNSPECIALIZED)];
        let ep_len = 3 + (main_name.len() + 4) as i32 / 4 + interface_vars.len() as i32;
        self.write_op_code(spv_op::ENTRY_POINT, ep_len, &mut out_target);
        let model = if kind.is_vertex() {
            exec_model::VERTEX
        } else if kind.is_fragment() {
            exec_model::FRAGMENT
        } else {
            exec_model::GL_COMPUTE
        };
        self.push_word(model as i32, &mut out_target);
        self.push_word(entry_point as i32, &mut out_target);
        self.write_string(&main_name, &mut out_target);
        for var in interface_vars {
            self.push_word(var as i32, &mut out_target);
        }

        if kind.is_fragment() {
            self.write_inst_2(
                spv_op::EXECUTION_MODE,
                entry_point as i32,
                exec_mode::ORIGIN_UPPER_LEFT as i32,
                &mut out_target,
            );
        } else if kind.is_compute() {
            self.write_inst_5(
                spv_op::EXECUTION_MODE,
                entry_point as i32,
                exec_mode::LOCAL_SIZE as i32,
                local_size_x,
                local_size_y,
                local_size_z,
                &mut out_target,
            );
            if maximally_reconverges {
                self.write_inst_2(
                    spv_op::EXECUTION_MODE,
                    entry_point as i32,
                    exec_mode::MAXIMALLY_RECONVERGES_KHR as i32,
                    &mut out_target,
                );
            }
        }

        for idx in 0..num_elements {
            if let ProgramElementIr::Extension { ref name } = self.prog.elements[idx] {
                let n = name.clone();
                self.write_inst_str(spv_op::SOURCE_EXTENSION, &n, &mut out_target);
            }
        }

        out.extend_from_slice(&self.name_buffer);
        out.extend_from_slice(&self.decoration_buffer);
        out.extend_from_slice(&self.constant_buffer);
        out.extend_from_slice(&body);
    }

    fn generate_code(&mut self) -> SpirvBlob {
        let mut out = SpirvBlob::with_capacity(2048);
        out.push(SPV_MAGIC_NUMBER);
        out.push(SPIRV_VERSION);
        out.push(SKSL_MAGIC);
        out.push(0); // Placeholder for ID bound
        out.push(0); // Reserved schema word
        self.write_instructions(&mut out);
        out[3] = self.id_count;
        out
    }
}
