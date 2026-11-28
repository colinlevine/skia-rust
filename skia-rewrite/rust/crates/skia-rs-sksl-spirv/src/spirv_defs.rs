//! SPIR-V 1.0–1.3 binary constants, opcodes, GLSL.std.450 extended opcodes,
//! capabilities, decorations, builtins, and storage class definitions.
//!
//! Matches `src/sksl/spirv.h`, `src/sksl/GLSL.std.450.h`, `src/sksl/codegen/SkSLCodeGenTypes.h`,
//! `src/sksl/codegen/SkSLSPIRVCodeGenerator.h`, and `src/sksl/SkSLCompiler.h` verbatim.

/// SPIR-V magic number (`SpvMagicNumber`).
pub const SPV_MAGIC_NUMBER: u32 = 0x0723_0203;

/// SPIR-V version emitted by `SkSL::ToSPIRV` (`kSPIRVVersion = 0x00010300`, SPIR-V 1.3).
pub const SPIRV_VERSION: u32 = 0x0001_0300;

/// Skia's SPIR-V generator magic number (`SKSL_MAGIC = 0x001F0000`, vendor ID 31).
pub const SKSL_MAGIC: u32 = 0x001F_0000;

/// Sentinel invalid `SpvId` (`SPIRVCodeGenerator::NA = (SpvId)-1`).
pub const SPV_ID_NA: u32 = u32::MAX;

/// Texture sharpening LOD bias (`CodeGenerator::kSharpenTexturesBias = -.475f`).
pub const SHARPEN_TEXTURES_BIAS: f32 = -0.475_f32;

/// Name of the RTFlip synthetic uniform (`SKSL_RTFLIP_NAME`).
pub const SKSL_RTFLIP_NAME: &str = "u_skRTFlip";

/// Reserved SPIR-V IDs from `SkSL::spirv::ReservedId`.
pub mod reserved_id {
    pub const INVALID: u32 = 0;
    pub const TYPE_INT: u32 = 1;
    pub const TYPE_POINTER_INPUT_INT: u32 = 2;
    pub const TYPE_IMAGE_SUBPASS_DATA: u32 = 3;
    pub const VARIABLE_IMAGE_SUBPASS_DATA: u32 = 4;
    pub const FIRST_UNRESERVED: u32 = 5;
}

/// SkSL builtin IDs from `src/sksl/SkSLCompiler.h` and `SkSLSPIRVCodeGenerator.cpp`.
pub mod builtin_id {
    pub const SK_POSITION: i32 = 0;
    pub const SK_POINTSIZE: i32 = 1;
    pub const SK_FRAGCOORD: i32 = 15;
    pub const SK_CLOCKWISE: i32 = 17;
    pub const SK_SAMPLEMASKIN: i32 = 20;
    pub const SK_NUMWORKGROUPS: i32 = 24;
    pub const SK_WORKGROUPID: i32 = 26;
    pub const SK_LOCALINVOCATIONID: i32 = 27;
    pub const SK_GLOBALINVOCATIONID: i32 = 28;
    pub const SK_LOCALINVOCATIONINDEX: i32 = 29;
    pub const SK_SUBGROUPSIZE: i32 = 36;
    pub const SK_SUBGROUPID: i32 = 40;
    pub const SK_SUBGROUPINVOCATIONID: i32 = 41;
    pub const SK_VERTEXID: i32 = 42;
    pub const SK_INSTANCEID: i32 = 43;
    pub const SK_FRAGCOLOR: i32 = 10001;
    pub const SK_LASTFRAGCOLOR: i32 = 10008;
    pub const SK_SECONDARYFRAGCOLOR: i32 = 10012;
    pub const SK_SAMPLEMASK: i32 = 10020;

    pub const DEVICE_FRAGCOORDS: i32 = -1000;
    pub const DEVICE_CLOCKWISE: i32 = -1001;

    #[inline]
    pub const fn is_subgroup_builtin(builtin: i32) -> bool {
        builtin == SK_SUBGROUPSIZE
            || builtin == SK_SUBGROUPID
            || builtin == SK_SUBGROUPINVOCATIONID
    }
}

/// SPIR-V `SpvExecutionModel` values.
pub mod exec_model {
    pub const VERTEX: u32 = 0;
    pub const FRAGMENT: u32 = 4;
    pub const GL_COMPUTE: u32 = 5;
}

/// SPIR-V `SpvAddressingModel` values.
pub mod addressing_model {
    pub const LOGICAL: u32 = 0;
}

/// SPIR-V `SpvMemoryModel` values.
pub mod memory_model {
    pub const GLSL450: u32 = 1;
}

/// SPIR-V `SpvExecutionMode` values.
pub mod exec_mode {
    pub const ORIGIN_UPPER_LEFT: u32 = 7;
    pub const LOCAL_SIZE: u32 = 17;
    pub const MAXIMALLY_RECONVERGES_KHR: u32 = 6023;
}

/// SPIR-V `SpvStorageClass` values.
pub mod spv_storage_class {
    pub const UNIFORM_CONSTANT: u32 = 0;
    pub const INPUT: u32 = 1;
    pub const UNIFORM: u32 = 2;
    pub const OUTPUT: u32 = 3;
    pub const WORKGROUP: u32 = 4;
    pub const CROSS_WORKGROUP: u32 = 5;
    pub const PRIVATE: u32 = 6;
    pub const FUNCTION: u32 = 7;
    pub const GENERIC: u32 = 8;
    pub const PUSH_CONSTANT: u32 = 9;
    pub const ATOMIC_COUNTER: u32 = 10;
    pub const IMAGE: u32 = 11;
    pub const STORAGE_BUFFER: u32 = 12;
}

/// SkSL internal `StorageClass` distinguishing `Uniform` vs `StorageBuffer`
/// (both lower to `SpvStorageClassUniform` in SPIR-V 1.3 with `Block` vs `BufferBlock`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StorageClass {
    UniformConstant,
    Input,
    Uniform,
    StorageBuffer,
    Output,
    Workgroup,
    CrossWorkgroup,
    Private,
    Function,
    Generic,
    PushConstant,
    AtomicCounter,
    Image,
}

impl StorageClass {
    #[inline]
    pub const fn to_spv(self) -> u32 {
        match self {
            StorageClass::UniformConstant => spv_storage_class::UNIFORM_CONSTANT,
            StorageClass::Input => spv_storage_class::INPUT,
            StorageClass::Uniform => spv_storage_class::UNIFORM,
            // Mirrors SkSLSPIRVCodeGenerator.cpp: SPIR-V 1.3 uses Uniform + BufferBlock.
            StorageClass::StorageBuffer => spv_storage_class::UNIFORM,
            StorageClass::Output => spv_storage_class::OUTPUT,
            StorageClass::Workgroup => spv_storage_class::WORKGROUP,
            StorageClass::CrossWorkgroup => spv_storage_class::CROSS_WORKGROUP,
            StorageClass::Private => spv_storage_class::PRIVATE,
            StorageClass::Function => spv_storage_class::FUNCTION,
            StorageClass::Generic => spv_storage_class::GENERIC,
            StorageClass::PushConstant => spv_storage_class::PUSH_CONSTANT,
            StorageClass::AtomicCounter => spv_storage_class::ATOMIC_COUNTER,
            StorageClass::Image => spv_storage_class::IMAGE,
        }
    }

    #[inline]
    pub const fn is_host_storage_class(self) -> bool {
        matches!(
            self,
            StorageClass::Uniform | StorageClass::StorageBuffer | StorageClass::PushConstant
        )
    }
}

/// SPIR-V `SpvDim` values.
pub mod spv_dim {
    pub const DIM_1D: i32 = 0;
    pub const DIM_2D: i32 = 1;
    pub const DIM_3D: i32 = 2;
    pub const DIM_CUBE: i32 = 3;
    pub const DIM_RECT: i32 = 4;
    pub const DIM_BUFFER: i32 = 5;
    pub const DIM_SUBPASS_DATA: i32 = 6;
    pub const DIM_TILE_IMAGE_DATA_EXT: i32 = 4173;
    pub const DIM_MAX: i32 = 0x7fff_ffff;
}

/// SPIR-V `SpvImageFormat` values.
pub mod image_format {
    pub const UNKNOWN: u32 = 0;
    pub const RGBA32F: u32 = 1;
    pub const R32F: u32 = 3;
    pub const RGBA8: u32 = 4;
}

/// SPIR-V `SpvImageOperandsMask` values.
pub mod image_operands {
    pub const NONE: u32 = 0;
    pub const BIAS: u32 = 0x0000_0001;
    pub const LOD: u32 = 0x0000_0002;
    pub const GRAD: u32 = 0x0000_0004;
    pub const SAMPLE: u32 = 0x0000_0040;
}

/// SPIR-V `SpvDecoration` values.
pub mod decoration {
    pub const RELAXED_PRECISION: u32 = 0;
    pub const BLOCK: u32 = 2;
    pub const BUFFER_BLOCK: u32 = 3;
    pub const COL_MAJOR: u32 = 5;
    pub const ARRAY_STRIDE: u32 = 6;
    pub const MATRIX_STRIDE: u32 = 7;
    pub const BUILT_IN: u32 = 11;
    pub const NO_PERSPECTIVE: u32 = 13;
    pub const FLAT: u32 = 14;
    pub const NON_WRITABLE: u32 = 24;
    pub const NON_READABLE: u32 = 25;
    pub const LOCATION: u32 = 30;
    pub const INDEX: u32 = 32;
    pub const BINDING: u32 = 33;
    pub const DESCRIPTOR_SET: u32 = 34;
    pub const OFFSET: u32 = 35;
    pub const INPUT_ATTACHMENT_INDEX: u32 = 43;
}

/// SPIR-V `SpvBuiltIn` values.
pub mod spv_builtin {
    pub const SAMPLE_MASK: i32 = 20;
}

/// SPIR-V `SpvSelectionControlMask` / `SpvLoopControlMask` / `SpvFunctionControlMask`.
pub mod control_mask {
    pub const SELECTION_NONE: u32 = 0;
    pub const LOOP_NONE: u32 = 0;
    pub const FUNCTION_NONE: u32 = 0;
}

/// SPIR-V `SpvMemorySemanticsMask` values.
pub mod memory_semantics {
    pub const NONE: u32 = 0;
    pub const ACQUIRE_RELEASE: u32 = 0x0000_0008;
    pub const UNIFORM_MEMORY: u32 = 0x0000_0040;
    pub const WORKGROUP_MEMORY: u32 = 0x0000_0100;
}

/// SPIR-V `SpvScope` values.
pub mod scope {
    pub const DEVICE: u32 = 1;
    pub const WORKGROUP: u32 = 2;
    pub const SUBGROUP: u32 = 3;
}

/// SPIR-V `SpvGroupOperation` values.
pub mod group_op {
    pub const REDUCE: u32 = 0;
    pub const INCLUSIVE_SCAN: u32 = 1;
    pub const EXCLUSIVE_SCAN: u32 = 2;
}

/// SPIR-V `SpvCapability` values.
pub mod capability {
    pub const SHADER: u32 = 1;
    pub const INPUT_ATTACHMENT: u32 = 40;
    pub const SAMPLED_BUFFER: u32 = 46;
    pub const IMAGE_QUERY: u32 = 50;
    pub const GROUP_NON_UNIFORM: u32 = 61;
    pub const GROUP_NON_UNIFORM_VOTE: u32 = 62;
    pub const GROUP_NON_UNIFORM_ARITHMETIC: u32 = 63;
    pub const GROUP_NON_UNIFORM_BALLOT: u32 = 64;
    pub const GROUP_NON_UNIFORM_SHUFFLE: u32 = 65;
}

/// SPIR-V `SpvOp` opcode values (from `src/sksl/spirv.h`).
pub mod spv_op {
    pub const NOP: u32 = 0;
    pub const UNDEF: u32 = 1;
    pub const SOURCE: u32 = 3;
    pub const SOURCE_EXTENSION: u32 = 4;
    pub const NAME: u32 = 5;
    pub const MEMBER_NAME: u32 = 6;
    pub const EXTENSION: u32 = 10;
    pub const EXT_INST_IMPORT: u32 = 11;
    pub const EXT_INST: u32 = 12;
    pub const MEMORY_MODEL: u32 = 14;
    pub const ENTRY_POINT: u32 = 15;
    pub const EXECUTION_MODE: u32 = 16;
    pub const CAPABILITY: u32 = 17;
    pub const TYPE_VOID: u32 = 19;
    pub const TYPE_BOOL: u32 = 20;
    pub const TYPE_INT: u32 = 21;
    pub const TYPE_FLOAT: u32 = 22;
    pub const TYPE_VECTOR: u32 = 23;
    pub const TYPE_MATRIX: u32 = 24;
    pub const TYPE_IMAGE: u32 = 25;
    pub const TYPE_SAMPLER: u32 = 26;
    pub const TYPE_SAMPLED_IMAGE: u32 = 27;
    pub const TYPE_ARRAY: u32 = 28;
    pub const TYPE_RUNTIME_ARRAY: u32 = 29;
    pub const TYPE_STRUCT: u32 = 30;
    pub const TYPE_POINTER: u32 = 32;
    pub const TYPE_FUNCTION: u32 = 33;
    pub const CONSTANT_TRUE: u32 = 41;
    pub const CONSTANT_FALSE: u32 = 42;
    pub const CONSTANT: u32 = 43;
    pub const CONSTANT_COMPOSITE: u32 = 44;
    pub const FUNCTION: u32 = 54;
    pub const FUNCTION_PARAMETER: u32 = 55;
    pub const FUNCTION_END: u32 = 56;
    pub const FUNCTION_CALL: u32 = 57;
    pub const VARIABLE: u32 = 59;
    pub const LOAD: u32 = 61;
    pub const STORE: u32 = 62;
    pub const ACCESS_CHAIN: u32 = 65;
    pub const DECORATE: u32 = 71;
    pub const MEMBER_DECORATE: u32 = 72;
    pub const VECTOR_EXTRACT_DYNAMIC: u32 = 77;
    pub const VECTOR_SHUFFLE: u32 = 79;
    pub const COMPOSITE_CONSTRUCT: u32 = 80;
    pub const COMPOSITE_EXTRACT: u32 = 81;
    pub const TRANSPOSE: u32 = 84;
    pub const SAMPLED_IMAGE: u32 = 86;
    pub const IMAGE_SAMPLE_IMPLICIT_LOD: u32 = 87;
    pub const IMAGE_SAMPLE_EXPLICIT_LOD: u32 = 88;
    pub const IMAGE_SAMPLE_PROJ_IMPLICIT_LOD: u32 = 91;
    pub const IMAGE_SAMPLE_PROJ_EXPLICIT_LOD: u32 = 92;
    pub const IMAGE_FETCH: u32 = 95;
    pub const IMAGE_READ: u32 = 98;
    pub const IMAGE_WRITE: u32 = 99;
    pub const IMAGE: u32 = 100;
    pub const IMAGE_QUERY_SIZE_LOD: u32 = 103;
    pub const IMAGE_QUERY_SIZE: u32 = 104;
    pub const CONVERT_F_TO_U: u32 = 109;
    pub const CONVERT_F_TO_S: u32 = 110;
    pub const CONVERT_S_TO_F: u32 = 111;
    pub const CONVERT_U_TO_F: u32 = 112;
    pub const BITCAST: u32 = 124;
    pub const S_NEGATE: u32 = 126;
    pub const F_NEGATE: u32 = 127;
    pub const I_ADD: u32 = 128;
    pub const F_ADD: u32 = 129;
    pub const I_SUB: u32 = 130;
    pub const F_SUB: u32 = 131;
    pub const I_MUL: u32 = 132;
    pub const F_MUL: u32 = 133;
    pub const U_DIV: u32 = 134;
    pub const S_DIV: u32 = 135;
    pub const F_DIV: u32 = 136;
    pub const U_MOD: u32 = 137;
    pub const S_MOD: u32 = 139;
    pub const F_MOD: u32 = 141;
    pub const VECTOR_TIMES_SCALAR: u32 = 142;
    pub const MATRIX_TIMES_SCALAR: u32 = 143;
    pub const VECTOR_TIMES_MATRIX: u32 = 144;
    pub const MATRIX_TIMES_VECTOR: u32 = 145;
    pub const MATRIX_TIMES_MATRIX: u32 = 146;
    pub const OUTER_PRODUCT: u32 = 147;
    pub const DOT: u32 = 148;
    pub const ANY: u32 = 154;
    pub const ALL: u32 = 155;
    pub const IS_NAN: u32 = 156;
    pub const IS_INF: u32 = 157;
    pub const LOGICAL_EQUAL: u32 = 164;
    pub const LOGICAL_NOT_EQUAL: u32 = 165;
    pub const LOGICAL_OR: u32 = 166;
    pub const LOGICAL_AND: u32 = 167;
    pub const LOGICAL_NOT: u32 = 168;
    pub const SELECT: u32 = 169;
    pub const I_EQUAL: u32 = 170;
    pub const I_NOT_EQUAL: u32 = 171;
    pub const U_GREATER_THAN: u32 = 172;
    pub const S_GREATER_THAN: u32 = 173;
    pub const U_GREATER_THAN_EQUAL: u32 = 174;
    pub const S_GREATER_THAN_EQUAL: u32 = 175;
    pub const U_LESS_THAN: u32 = 176;
    pub const S_LESS_THAN: u32 = 177;
    pub const U_LESS_THAN_EQUAL: u32 = 178;
    pub const S_LESS_THAN_EQUAL: u32 = 179;
    pub const F_ORD_EQUAL: u32 = 180;
    pub const F_UNORD_NOT_EQUAL: u32 = 183;
    pub const F_ORD_LESS_THAN: u32 = 184;
    pub const F_ORD_GREATER_THAN: u32 = 186;
    pub const F_ORD_LESS_THAN_EQUAL: u32 = 188;
    pub const F_ORD_GREATER_THAN_EQUAL: u32 = 190;
    pub const SHIFT_RIGHT_LOGICAL: u32 = 194;
    pub const SHIFT_RIGHT_ARITHMETIC: u32 = 195;
    pub const SHIFT_LEFT_LOGICAL: u32 = 196;
    pub const BITWISE_OR: u32 = 197;
    pub const BITWISE_XOR: u32 = 198;
    pub const BITWISE_AND: u32 = 199;
    pub const NOT: u32 = 200;
    pub const BIT_COUNT: u32 = 205;
    pub const D_PDX: u32 = 207;
    pub const D_PDY: u32 = 208;
    pub const FWIDTH: u32 = 209;
    pub const CONTROL_BARRIER: u32 = 224;
    pub const ATOMIC_LOAD: u32 = 227;
    pub const ATOMIC_STORE: u32 = 228;
    pub const ATOMIC_I_ADD: u32 = 234;
    pub const ATOMIC_U_MIN: u32 = 237;
    pub const ATOMIC_U_MAX: u32 = 239;
    pub const PHI: u32 = 245;
    pub const LOOP_MERGE: u32 = 246;
    pub const SELECTION_MERGE: u32 = 247;
    pub const LABEL: u32 = 248;
    pub const BRANCH: u32 = 249;
    pub const BRANCH_CONDITIONAL: u32 = 250;
    pub const SWITCH: u32 = 251;
    pub const KILL: u32 = 252;
    pub const RETURN: u32 = 253;
    pub const RETURN_VALUE: u32 = 254;
    pub const UNREACHABLE: u32 = 255;
    pub const GROUP_NON_UNIFORM_ALL: u32 = 334;
    pub const GROUP_NON_UNIFORM_ANY: u32 = 335;
    pub const GROUP_NON_UNIFORM_BROADCAST: u32 = 337;
    pub const GROUP_NON_UNIFORM_BROADCAST_FIRST: u32 = 338;
    pub const GROUP_NON_UNIFORM_BALLOT: u32 = 339;
    pub const GROUP_NON_UNIFORM_SHUFFLE: u32 = 345;
    pub const GROUP_NON_UNIFORM_I_ADD: u32 = 349;
    pub const GROUP_NON_UNIFORM_F_ADD: u32 = 350;
    pub const GROUP_NON_UNIFORM_S_MIN: u32 = 353;
    pub const GROUP_NON_UNIFORM_U_MIN: u32 = 354;
    pub const GROUP_NON_UNIFORM_F_MIN: u32 = 355;
    pub const GROUP_NON_UNIFORM_S_MAX: u32 = 356;
    pub const GROUP_NON_UNIFORM_U_MAX: u32 = 357;
    pub const GROUP_NON_UNIFORM_F_MAX: u32 = 358;

    #[inline]
    pub const fn is_control_flow(op: u32) -> bool {
        matches!(
            op,
            RETURN | RETURN_VALUE | KILL | SWITCH | BRANCH | BRANCH_CONDITIONAL
        )
    }

    #[inline]
    pub const fn is_globally_reachable(op: u32) -> bool {
        matches!(
            op,
            CONSTANT
                | CONSTANT_TRUE
                | CONSTANT_FALSE
                | CONSTANT_COMPOSITE
                | TYPE_VOID
                | TYPE_INT
                | TYPE_FLOAT
                | TYPE_BOOL
                | TYPE_VECTOR
                | TYPE_MATRIX
                | TYPE_ARRAY
                | TYPE_POINTER
                | TYPE_FUNCTION
                | TYPE_RUNTIME_ARRAY
                | TYPE_STRUCT
                | TYPE_IMAGE
                | TYPE_SAMPLED_IMAGE
                | TYPE_SAMPLER
                | VARIABLE
                | FUNCTION
                | FUNCTION_PARAMETER
                | FUNCTION_END
                | EXECUTION_MODE
                | MEMORY_MODEL
                | CAPABILITY
                | EXTENSION
                | EXT_INST_IMPORT
                | ENTRY_POINT
                | SOURCE
                | SOURCE_EXTENSION
                | NAME
                | MEMBER_NAME
                | DECORATE
                | MEMBER_DECORATE
        )
    }
}

/// `GLSL.std.450` extended instruction opcodes (from `src/sksl/GLSL.std.450.h`).
pub mod glsl_std_450 {
    pub const ROUND: u32 = 1;
    pub const ROUND_EVEN: u32 = 2;
    pub const TRUNC: u32 = 3;
    pub const F_ABS: u32 = 4;
    pub const S_ABS: u32 = 5;
    pub const F_SIGN: u32 = 6;
    pub const S_SIGN: u32 = 7;
    pub const FLOOR: u32 = 8;
    pub const CEIL: u32 = 9;
    pub const FRACT: u32 = 10;
    pub const RADIANS: u32 = 11;
    pub const DEGREES: u32 = 12;
    pub const SIN: u32 = 13;
    pub const COS: u32 = 14;
    pub const TAN: u32 = 15;
    pub const ASIN: u32 = 16;
    pub const ACOS: u32 = 17;
    pub const ATAN: u32 = 18;
    pub const SINH: u32 = 19;
    pub const COSH: u32 = 20;
    pub const TANH: u32 = 21;
    pub const ASINH: u32 = 22;
    pub const ACOSH: u32 = 23;
    pub const ATANH: u32 = 24;
    pub const ATAN2: u32 = 25;
    pub const POW: u32 = 26;
    pub const EXP: u32 = 27;
    pub const LOG: u32 = 28;
    pub const EXP2: u32 = 29;
    pub const LOG2: u32 = 30;
    pub const SQRT: u32 = 31;
    pub const INVERSE_SQRT: u32 = 32;
    pub const DETERMINANT: u32 = 33;
    pub const MATRIX_INVERSE: u32 = 34;
    pub const MODF: u32 = 35;
    pub const F_MIN: u32 = 37;
    pub const U_MIN: u32 = 38;
    pub const S_MIN: u32 = 39;
    pub const F_MAX: u32 = 40;
    pub const U_MAX: u32 = 41;
    pub const S_MAX: u32 = 42;
    pub const F_CLAMP: u32 = 43;
    pub const U_CLAMP: u32 = 44;
    pub const S_CLAMP: u32 = 45;
    pub const F_MIX: u32 = 46;
    pub const STEP: u32 = 48;
    pub const SMOOTH_STEP: u32 = 49;
    pub const FMA: u32 = 50;
    pub const FREXP: u32 = 51;
    pub const LDEXP: u32 = 53;
    pub const PACK_SNORM_4X8: u32 = 54;
    pub const PACK_UNORM_4X8: u32 = 55;
    pub const PACK_SNORM_2X16: u32 = 56;
    pub const PACK_UNORM_2X16: u32 = 57;
    pub const PACK_HALF_2X16: u32 = 58;
    pub const UNPACK_SNORM_2X16: u32 = 60;
    pub const UNPACK_UNORM_2X16: u32 = 61;
    pub const UNPACK_HALF_2X16: u32 = 62;
    pub const UNPACK_SNORM_4X8: u32 = 63;
    pub const UNPACK_UNORM_4X8: u32 = 64;
    pub const LENGTH: u32 = 66;
    pub const DISTANCE: u32 = 67;
    pub const CROSS: u32 = 68;
    pub const NORMALIZE: u32 = 69;
    pub const FACE_FORWARD: u32 = 70;
    pub const REFLECT: u32 = 71;
    pub const REFRACT: u32 = 72;
    pub const FIND_I_LSB: u32 = 73;
    pub const FIND_S_MSB: u32 = 74;
    pub const FIND_U_MSB: u32 = 75;
}
