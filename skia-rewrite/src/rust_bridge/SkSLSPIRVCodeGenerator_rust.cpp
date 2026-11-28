/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.10 C++/Rust FFI bridge (`skia_rust_sksl_spirv`):
// Replaces:
//   src/sksl/codegen/SkSLSPIRVCodeGenerator.cpp
//
// All SPIR-V 1.3 binary code generation logic (header/magic/version/bound,
// reserved IDs, capabilities/extensions, GLSL.std.450 & SPIR-V intrinsics,
// type/constant/instruction deduplication, std140/std430 struct/array layout,
// LValue pointer/swizzle lowering, CFG blocks/merges/phis, RTFlip, subgroup
// ops, atomics, compute buffers/textures, and error diagnostics) lives in
// `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-spirv`.

#include "src/sksl/codegen/SkSLSPIRVCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTraceEvent.h"
#include "src/sksl/GLSL.std.450.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLMemoryLayout.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorCompoundCast.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
#include "src/sksl/ir/SkSLConstructorScalarCast.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLExtension.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/spirv.h"

#include <cstddef>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

namespace {

constexpr uint32_t kInvalidId = std::numeric_limits<uint32_t>::max();

// ============================================================================
// Shared #[repr(C)] FFI Structs (verified below with compile-time static_asserts)
// ============================================================================

struct SkiaRsSpirvPosition {
    int32_t start_offset;
    int32_t end_offset;
};

struct SkiaRsSpirvLayout {
    int32_t flags;
    int32_t location;
    int32_t offset;
    int32_t binding;
    int32_t texture;
    int32_t sampler;
    int32_t index;
    int32_t set;
    int32_t builtin;
    int32_t input_attachment_index;
    int32_t local_size_x;
    int32_t local_size_y;
    int32_t local_size_z;
};

struct SkiaRsSpirvCaps {
    bool force_std430_array_layout;
    bool subgroup_support;
    bool cannot_use_relaxed_precision_on_image_sample;
    bool dual_source_blending_support;
    bool rewrite_matrix_vector_multiply;
    bool must_declare_fragment_front_facing;
    bool subgroup_maximal_reconvergence;
    uint8_t _pad;
};

struct SkiaRsSpirvSettings {
    int32_t rt_flip_offset;
    int32_t rt_flip_binding;
    int32_t rt_flip_set;
    int32_t default_uniform_set;
    int32_t default_uniform_binding;
    int8_t kind;
    uint8_t rt_flip_uniform;
    bool force_high_precision;
    bool sharpen_textures;
    bool force_no_rt_flip;
    bool use_vulkan_push_constants_for_ganesh_rt_adjust;
    uint8_t _pad[2];
};

struct SkiaRsSpirvBuiltinTypeIds {
    uint32_t void_ty;
    uint32_t bool_ty;
    uint32_t bool2_ty;
    uint32_t bool3_ty;
    uint32_t bool4_ty;
    uint32_t int_ty;
    uint32_t int2_ty;
    uint32_t int3_ty;
    uint32_t int4_ty;
    uint32_t short_ty;
    uint32_t short2_ty;
    uint32_t short3_ty;
    uint32_t short4_ty;
    uint32_t uint_ty;
    uint32_t uint2_ty;
    uint32_t uint3_ty;
    uint32_t uint4_ty;
    uint32_t ushort_ty;
    uint32_t ushort2_ty;
    uint32_t ushort3_ty;
    uint32_t ushort4_ty;
    uint32_t float_ty;
    uint32_t float2_ty;
    uint32_t float3_ty;
    uint32_t float4_ty;
    uint32_t half_ty;
    uint32_t half2_ty;
    uint32_t half3_ty;
    uint32_t half4_ty;
    uint32_t sampler_ty;
    uint32_t atomic_uint_ty;
};

struct SkiaRsSpirvFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsSpirvPosition pos;
    SkiaRsSpirvLayout layout;
    int32_t modifier_flags;
    uint32_t type_id;
    uint32_t _pad;
};

struct SkiaRsSpirvTypeDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* display_name_ptr;
    size_t display_name_len;
    SkiaRsSpirvPosition pos;
    uint32_t resolved_type;
    uint32_t component_type;
    uint32_t texture_type;
    int32_t columns;
    int32_t rows;
    int32_t bit_width;
    int32_t dimensions;
    int8_t type_kind;
    int8_t number_kind;
    int8_t texture_access;
    bool is_depth;
    bool is_arrayed_texture;
    bool is_multisampled;
    uint8_t _pad[6];
};

struct SkiaRsSpirvVarDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsSpirvPosition pos;
    SkiaRsSpirvLayout layout;
    uint32_t type_id;
    int32_t modifier_flags;
    int8_t storage;
    bool is_builtin;
    uint8_t _pad[2];
};

struct SkiaRsSpirvFuncDeclDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    const uint8_t* description_ptr;
    size_t description_len;
    SkiaRsSpirvPosition pos;
    uint32_t return_type;
    int8_t intrinsic_kind;
    bool is_main;
    bool has_definition;
    uint8_t _pad;
};

enum class FfiSpirvExprKind : uint8_t {
    Binary = 0,
    ConstructorArrayCast = 1,
    ConstructorArray = 2,
    ConstructorStruct = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorMatrixResize = 5,
    ConstructorScalarCast = 6,
    ConstructorSplat = 7,
    ConstructorCompound = 8,
    ConstructorCompoundCast = 9,
    Empty = 10,
    FieldAccess = 11,
    FunctionCall = 12,
    Literal = 13,
    Prefix = 14,
    Postfix = 15,
    Swizzle = 16,
    VariableReference = 17,
    Ternary = 18,
    Index = 19,
};

struct SkiaRsSpirvExprDesc {
    double double_val;
    int64_t const_int_val;
    SkiaRsSpirvPosition pos;
    uint32_t expr_type;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    uint8_t kind;
    uint8_t op;
    bool is_compile_time_constant;
    bool has_constant_value;
    bool has_const_int;
    uint8_t _pad[3];
};

struct SkiaRsSpirvSwitchCaseDesc {
    int64_t value;
    uint32_t stmt;
    bool is_default;
    uint8_t _pad[3];
};

enum class FfiSpirvStmtKind : uint8_t {
    Nop = 0,
    Block = 1,
    Expression = 2,
    Return = 3,
    VarDeclaration = 4,
    If = 5,
    For = 6,
    Do = 7,
    Switch = 8,
    Break = 9,
    Continue = 10,
    Discard = 11,
};

struct SkiaRsSpirvStmtDesc {
    SkiaRsSpirvPosition pos;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    uint32_t d;
    uint8_t kind;
    bool is_empty;
    uint8_t _pad[2];
};

enum class FfiSpirvElementKind : uint8_t {
    Extension = 0,
    Function = 1,
    GlobalVar = 2,
    InterfaceBlock = 3,
    Modifiers = 4,
    Other = 5,
};

struct SkiaRsSpirvElementDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsSpirvPosition pos;
    SkiaRsSpirvLayout layout;
    uint32_t a;
    uint32_t b;
    uint8_t kind;
    uint8_t _pad[3];
};

struct SkiaRsSpirvSpecMappingDesc {
    const uint8_t* desc_ptr;
    size_t desc_len;
    uint32_t param_var;
    uint32_t expr_id;
};

// ============================================================================
// Mandatory Compile-Time static_asserts Verifying Every Shared Enum & Struct
// ============================================================================

// SPIR-V header / reserved IDs
static_assert(SpvMagicNumber == 0x07230203u);
static_assert(SkSL::kSPIRVVersion == 0x00010300u);
static_assert(SkSL::spirv::kIdInvalid == 0);
static_assert(SkSL::spirv::kIdTypeInt == 1);
static_assert(SkSL::spirv::kIdTypePointerInputInt == 2);
static_assert(SkSL::spirv::kIdTypeImageSubpassData == 3);
static_assert(SkSL::spirv::kIdVariableImageSubpassData == 4);
static_assert(SkSL::spirv::kIdFirstUnreserved == 5);

// SPIR-V ExecutionModel / AddressingModel / MemoryModel / ExecutionMode / StorageClass
static_assert(SpvExecutionModelVertex == 0);
static_assert(SpvExecutionModelFragment == 4);
static_assert(SpvExecutionModelGLCompute == 5);
static_assert(SpvAddressingModelLogical == 0);
static_assert(SpvMemoryModelGLSL450 == 1);
static_assert(SpvExecutionModeOriginUpperLeft == 7);
static_assert(SpvExecutionModeLocalSize == 17);
static_assert(SpvExecutionModeMaximallyReconvergesKHR == 6023);
static_assert(SpvStorageClassUniformConstant == 0);
static_assert(SpvStorageClassInput == 1);
static_assert(SpvStorageClassUniform == 2);
static_assert(SpvStorageClassOutput == 3);
static_assert(SpvStorageClassWorkgroup == 4);
static_assert(SpvStorageClassCrossWorkgroup == 5);
static_assert(SpvStorageClassPrivate == 6);
static_assert(SpvStorageClassFunction == 7);
static_assert(SpvStorageClassGeneric == 8);
static_assert(SpvStorageClassPushConstant == 9);
static_assert(SpvStorageClassAtomicCounter == 10);
static_assert(SpvStorageClassImage == 11);
static_assert(SpvStorageClassStorageBuffer == 12);

// SPIR-V Capabilities / Decorations / Scopes / GroupOps / ImageFormat / Operands
static_assert(SpvCapabilityShader == 1);
static_assert(SpvCapabilityInputAttachment == 40);
static_assert(SpvCapabilitySampledBuffer == 46);
static_assert(SpvCapabilityImageQuery == 50);
static_assert(SpvCapabilityGroupNonUniform == 61);
static_assert(SpvCapabilityGroupNonUniformVote == 62);
static_assert(SpvCapabilityGroupNonUniformArithmetic == 63);
static_assert(SpvCapabilityGroupNonUniformBallot == 64);
static_assert(SpvCapabilityGroupNonUniformShuffle == 65);
static_assert(SpvDecorationRelaxedPrecision == 0);
static_assert(SpvDecorationBlock == 2);
static_assert(SpvDecorationBufferBlock == 3);
static_assert(SpvDecorationColMajor == 5);
static_assert(SpvDecorationArrayStride == 6);
static_assert(SpvDecorationMatrixStride == 7);
static_assert(SpvDecorationBuiltIn == 11);
static_assert(SpvDecorationNoPerspective == 13);
static_assert(SpvDecorationFlat == 14);
static_assert(SpvDecorationNonWritable == 24);
static_assert(SpvDecorationNonReadable == 25);
static_assert(SpvDecorationLocation == 30);
static_assert(SpvDecorationIndex == 32);
static_assert(SpvDecorationBinding == 33);
static_assert(SpvDecorationDescriptorSet == 34);
static_assert(SpvDecorationOffset == 35);
static_assert(SpvDecorationInputAttachmentIndex == 43);
static_assert(SpvScopeDevice == 1);
static_assert(SpvScopeWorkgroup == 2);
static_assert(SpvScopeSubgroup == 3);
static_assert(SpvGroupOperationReduce == 0);
static_assert(SpvGroupOperationInclusiveScan == 1);
static_assert(SpvGroupOperationExclusiveScan == 2);
static_assert(SpvImageFormatUnknown == 0);
static_assert(SpvImageFormatRgba32f == 1);
static_assert(SpvImageFormatR32f == 3);
static_assert(SpvImageFormatRgba8 == 4);
static_assert(SpvImageOperandsBiasMask == 0x1);
static_assert(SpvImageOperandsLodMask == 0x2);
static_assert(SpvImageOperandsGradMask == 0x4);
static_assert(SpvImageOperandsSampleMask == 0x40);
static_assert(SpvBuiltInSampleMask == 20);
static_assert(GLSLstd450Round == 1);
static_assert(GLSLstd450FMix == 46);
static_assert(GLSLstd450FindUMsb == 75);

// ProgramKind
static_assert(sizeof(SkSL::ProgramKind) == 1);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kVertex) == 1);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kCompute) == 2);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kGraphiteFragment) == 3);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kGraphiteVertex) == 4);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeColorFilter) == 5);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeShader) == 6);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeBlender) == 7);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeColorFilter) == 8);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeShader) == 9);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeBlender) == 10);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshVertex) == 11);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshFragment) == 12);

// OperatorKind
static_assert(sizeof(SkSL::OperatorKind) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUS) == 0);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUS) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::STAR) == 2);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SLASH) == 3);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PERCENT) == 4);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHL) == 5);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHR) == 6);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALNOT) == 7);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALAND) == 8);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALOR) == 9);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALXOR) == 10);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISENOT) == 11);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEAND) == 12);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEOR) == 13);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEXOR) == 14);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQ) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQEQ) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::NEQ) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LT) == 18);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GT) == 19);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LTEQ) == 20);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GTEQ) == 21);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSEQ) == 22);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSEQ) == 23);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::STAREQ) == 24);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SLASHEQ) == 25);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PERCENTEQ) == 26);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHLEQ) == 27);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHREQ) == 28);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEANDEQ) == 29);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEOREQ) == 30);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEXOREQ) == 31);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSPLUS) == 32);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSMINUS) == 33);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::COMMA) == 34);

// IntrinsicKind
static_assert(sizeof(SkSL::IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_abs_IntrinsicKind) == 0);
static_assert(static_cast<int8_t>(SkSL::k_atan_IntrinsicKind) == 8);
static_assert(static_cast<int8_t>(SkSL::k_atomicAdd_IntrinsicKind) == 9);
static_assert(static_cast<int8_t>(SkSL::k_atomicStore_IntrinsicKind) == 13);
static_assert(static_cast<int8_t>(SkSL::k_dFdx_IntrinsicKind) == 22);
static_assert(static_cast<int8_t>(SkSL::k_dFdy_IntrinsicKind) == 23);
static_assert(static_cast<int8_t>(SkSL::k_fwidth_IntrinsicKind) == 40);
static_assert(static_cast<int8_t>(SkSL::k_matrixCompMult_IntrinsicKind) == 54);
static_assert(static_cast<int8_t>(SkSL::k_mix_IntrinsicKind) == 58);
static_assert(static_cast<int8_t>(SkSL::k_sample_IntrinsicKind) == 76);
static_assert(static_cast<int8_t>(SkSL::k_sampleGrad_IntrinsicKind) == 77);
static_assert(static_cast<int8_t>(SkSL::k_sampleLod_IntrinsicKind) == 78);
static_assert(static_cast<int8_t>(SkSL::k_saturate_IntrinsicKind) == 79);
static_assert(static_cast<int8_t>(SkSL::k_storageBarrier_IntrinsicKind) == 86);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAdd_IntrinsicKind) == 87);
static_assert(static_cast<int8_t>(SkSL::k_subgroupShuffle_IntrinsicKind) == 97);
static_assert(static_cast<int8_t>(SkSL::k_subpassLoad_IntrinsicKind) == 98);
static_assert(static_cast<int8_t>(SkSL::k_textureHeight_IntrinsicKind) == 101);
static_assert(static_cast<int8_t>(SkSL::k_textureWrite_IntrinsicKind) == 105);
static_assert(static_cast<int8_t>(SkSL::k_workgroupBarrier_IntrinsicKind) == 115);
static_assert(static_cast<int8_t>(SkSL::k_workgroupUniformLoad_IntrinsicKind) == 116);

// Type::TypeKind, Type::NumberKind, Type::TextureAccess, VariableStorage
static_assert(sizeof(SkSL::Type::TypeKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kArray) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kAtomic) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kGeneric) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kLiteral) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kMatrix) == 4);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kOther) == 5);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kSampler) == 6);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kSeparateSampler) == 7);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kScalar) == 8);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kStruct) == 9);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kTexture) == 10);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kVector) == 11);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kVoid) == 12);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kColorFilter) == 13);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kShader) == 14);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kBlender) == 15);
static_assert(SkSL::Type::kUnsizedArray == -1);

static_assert(sizeof(SkSL::Type::NumberKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(sizeof(SkSL::Type::TextureAccess) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kSample) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kRead) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kReadWrite) == 3);

static_assert(sizeof(SkSL::VariableStorage) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kParameter) == 3);

// MemoryLayout::Standard
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::k140) == 0);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::k430) == 1);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kMetal) == 2);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLUniform_Base) == 3);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLUniform_EnableF16) == 4);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLStorage_Base) == 5);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLStorage_EnableF16) == 6);

// SpvDim
static_assert(static_cast<int32_t>(SpvDim1D) == 0);
static_assert(static_cast<int32_t>(SpvDim2D) == 1);
static_assert(static_cast<int32_t>(SpvDim3D) == 2);
static_assert(static_cast<int32_t>(SpvDimCube) == 3);
static_assert(static_cast<int32_t>(SpvDimRect) == 4);
static_assert(static_cast<int32_t>(SpvDimBuffer) == 5);
static_assert(static_cast<int32_t>(SpvDimSubpassData) == 6);
static_assert(static_cast<int32_t>(SpvDimTileImageDataEXT) == 4173);
static_assert(static_cast<int32_t>(SpvDimMax) == 0x7fffffff);

// ModifierFlag & LayoutFlag
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kFlat) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoPerspective) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kBuffer) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWorkgroup) == (1 << 13));

static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kPushConstant) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kVulkan) == (1 << 13));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kMetal) == (1 << 14));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kWebGPU) == (1 << 15));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kDirect3D) == (1 << 16));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kRGBA8) == (1 << 17));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kRGBA32F) == (1 << 18));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kR32F) == (1 << 19));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeX) == (1 << 20));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeY) == (1 << 21));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeZ) == (1 << 22));

// Builtin IDs & RTFlip
static_assert(SkSL::Program::Interface::kRTFlip_None == 0);
static_assert(SK_POSITION_BUILTIN == 0);
static_assert(SK_POINTSIZE_BUILTIN == 1);
static_assert(SK_FRAGCOORD_BUILTIN == 15);
static_assert(SK_CLOCKWISE_BUILTIN == 17);
static_assert(SK_SAMPLEMASKIN_BUILTIN == 20);
static_assert(SK_SUBGROUPSIZE_BUILTIN == 36);
static_assert(SK_SUBGROUPID_BUILTIN == 40);
static_assert(SK_SUBGROUPINVOCATIONID_BUILTIN == 41);
static_assert(SK_VERTEXID_BUILTIN == 42);
static_assert(SK_INSTANCEID_BUILTIN == 43);
static_assert(SK_FRAGCOLOR_BUILTIN == 10001);
static_assert(SK_SECONDARYFRAGCOLOR_BUILTIN == 10012);
static_assert(SK_SAMPLEMASK_BUILTIN == 10020);
static_assert(SkSL::Analysis::kUnspecialized == -1);

// Struct size and field offset static_asserts (matching Rust #[repr(C)])
static_assert(sizeof(SkiaRsSpirvPosition) == 8);
static_assert(offsetof(SkiaRsSpirvPosition, start_offset) == 0);
static_assert(offsetof(SkiaRsSpirvPosition, end_offset) == 4);

static_assert(sizeof(SkiaRsSpirvLayout) == 52);
static_assert(offsetof(SkiaRsSpirvLayout, flags) == 0);
static_assert(offsetof(SkiaRsSpirvLayout, location) == 4);
static_assert(offsetof(SkiaRsSpirvLayout, offset) == 8);
static_assert(offsetof(SkiaRsSpirvLayout, binding) == 12);
static_assert(offsetof(SkiaRsSpirvLayout, texture) == 16);
static_assert(offsetof(SkiaRsSpirvLayout, sampler) == 20);
static_assert(offsetof(SkiaRsSpirvLayout, index) == 24);
static_assert(offsetof(SkiaRsSpirvLayout, set) == 28);
static_assert(offsetof(SkiaRsSpirvLayout, builtin) == 32);
static_assert(offsetof(SkiaRsSpirvLayout, input_attachment_index) == 36);
static_assert(offsetof(SkiaRsSpirvLayout, local_size_x) == 40);
static_assert(offsetof(SkiaRsSpirvLayout, local_size_y) == 44);
static_assert(offsetof(SkiaRsSpirvLayout, local_size_z) == 48);

static_assert(sizeof(SkiaRsSpirvCaps) == 8);
static_assert(offsetof(SkiaRsSpirvCaps, force_std430_array_layout) == 0);
static_assert(offsetof(SkiaRsSpirvCaps, subgroup_support) == 1);
static_assert(offsetof(SkiaRsSpirvCaps, cannot_use_relaxed_precision_on_image_sample) == 2);
static_assert(offsetof(SkiaRsSpirvCaps, dual_source_blending_support) == 3);
static_assert(offsetof(SkiaRsSpirvCaps, rewrite_matrix_vector_multiply) == 4);
static_assert(offsetof(SkiaRsSpirvCaps, must_declare_fragment_front_facing) == 5);
static_assert(offsetof(SkiaRsSpirvCaps, subgroup_maximal_reconvergence) == 6);

static_assert(sizeof(SkiaRsSpirvSettings) == 28);
static_assert(offsetof(SkiaRsSpirvSettings, rt_flip_offset) == 0);
static_assert(offsetof(SkiaRsSpirvSettings, rt_flip_binding) == 4);
static_assert(offsetof(SkiaRsSpirvSettings, rt_flip_set) == 8);
static_assert(offsetof(SkiaRsSpirvSettings, default_uniform_set) == 12);
static_assert(offsetof(SkiaRsSpirvSettings, default_uniform_binding) == 16);
static_assert(offsetof(SkiaRsSpirvSettings, kind) == 20);
static_assert(offsetof(SkiaRsSpirvSettings, rt_flip_uniform) == 21);
static_assert(offsetof(SkiaRsSpirvSettings, force_high_precision) == 22);
static_assert(offsetof(SkiaRsSpirvSettings, sharpen_textures) == 23);
static_assert(offsetof(SkiaRsSpirvSettings, force_no_rt_flip) == 24);
static_assert(offsetof(SkiaRsSpirvSettings, use_vulkan_push_constants_for_ganesh_rt_adjust) == 25);

static_assert(sizeof(SkiaRsSpirvBuiltinTypeIds) == 124);
static_assert(offsetof(SkiaRsSpirvBuiltinTypeIds, void_ty) == 0);
static_assert(offsetof(SkiaRsSpirvBuiltinTypeIds, atomic_uint_ty) == 120);

static_assert(sizeof(SkiaRsSpirvFieldDesc) == 88);
static_assert(offsetof(SkiaRsSpirvFieldDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvFieldDesc, name_len) == 8);
static_assert(offsetof(SkiaRsSpirvFieldDesc, pos) == 16);
static_assert(offsetof(SkiaRsSpirvFieldDesc, layout) == 24);
static_assert(offsetof(SkiaRsSpirvFieldDesc, modifier_flags) == 76);
static_assert(offsetof(SkiaRsSpirvFieldDesc, type_id) == 80);

static_assert(sizeof(SkiaRsSpirvTypeDesc) == 80);
static_assert(offsetof(SkiaRsSpirvTypeDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvTypeDesc, display_name_ptr) == 16);
static_assert(offsetof(SkiaRsSpirvTypeDesc, pos) == 32);
static_assert(offsetof(SkiaRsSpirvTypeDesc, resolved_type) == 40);
static_assert(offsetof(SkiaRsSpirvTypeDesc, component_type) == 44);
static_assert(offsetof(SkiaRsSpirvTypeDesc, texture_type) == 48);
static_assert(offsetof(SkiaRsSpirvTypeDesc, columns) == 52);
static_assert(offsetof(SkiaRsSpirvTypeDesc, rows) == 56);
static_assert(offsetof(SkiaRsSpirvTypeDesc, bit_width) == 60);
static_assert(offsetof(SkiaRsSpirvTypeDesc, dimensions) == 64);
static_assert(offsetof(SkiaRsSpirvTypeDesc, type_kind) == 68);
static_assert(offsetof(SkiaRsSpirvTypeDesc, number_kind) == 69);
static_assert(offsetof(SkiaRsSpirvTypeDesc, texture_access) == 70);
static_assert(offsetof(SkiaRsSpirvTypeDesc, is_depth) == 71);
static_assert(offsetof(SkiaRsSpirvTypeDesc, is_arrayed_texture) == 72);
static_assert(offsetof(SkiaRsSpirvTypeDesc, is_multisampled) == 73);

static_assert(sizeof(SkiaRsSpirvVarDesc) == 88);
static_assert(offsetof(SkiaRsSpirvVarDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvVarDesc, pos) == 16);
static_assert(offsetof(SkiaRsSpirvVarDesc, layout) == 24);
static_assert(offsetof(SkiaRsSpirvVarDesc, type_id) == 76);
static_assert(offsetof(SkiaRsSpirvVarDesc, modifier_flags) == 80);
static_assert(offsetof(SkiaRsSpirvVarDesc, storage) == 84);
static_assert(offsetof(SkiaRsSpirvVarDesc, is_builtin) == 85);

static_assert(sizeof(SkiaRsSpirvFuncDeclDesc) == 64);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, mangled_name_ptr) == 16);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, description_ptr) == 32);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, pos) == 48);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, return_type) == 56);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, intrinsic_kind) == 60);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, is_main) == 61);
static_assert(offsetof(SkiaRsSpirvFuncDeclDesc, has_definition) == 62);

static_assert(sizeof(SkiaRsSpirvExprDesc) == 48);
static_assert(offsetof(SkiaRsSpirvExprDesc, double_val) == 0);
static_assert(offsetof(SkiaRsSpirvExprDesc, const_int_val) == 8);
static_assert(offsetof(SkiaRsSpirvExprDesc, pos) == 16);
static_assert(offsetof(SkiaRsSpirvExprDesc, expr_type) == 24);
static_assert(offsetof(SkiaRsSpirvExprDesc, a) == 28);
static_assert(offsetof(SkiaRsSpirvExprDesc, b) == 32);
static_assert(offsetof(SkiaRsSpirvExprDesc, c) == 36);
static_assert(offsetof(SkiaRsSpirvExprDesc, kind) == 40);
static_assert(offsetof(SkiaRsSpirvExprDesc, op) == 41);
static_assert(offsetof(SkiaRsSpirvExprDesc, is_compile_time_constant) == 42);
static_assert(offsetof(SkiaRsSpirvExprDesc, has_constant_value) == 43);
static_assert(offsetof(SkiaRsSpirvExprDesc, has_const_int) == 44);

static_assert(sizeof(SkiaRsSpirvSwitchCaseDesc) == 16);
static_assert(offsetof(SkiaRsSpirvSwitchCaseDesc, value) == 0);
static_assert(offsetof(SkiaRsSpirvSwitchCaseDesc, stmt) == 8);
static_assert(offsetof(SkiaRsSpirvSwitchCaseDesc, is_default) == 12);

static_assert(sizeof(SkiaRsSpirvStmtDesc) == 28);
static_assert(offsetof(SkiaRsSpirvStmtDesc, pos) == 0);
static_assert(offsetof(SkiaRsSpirvStmtDesc, a) == 8);
static_assert(offsetof(SkiaRsSpirvStmtDesc, b) == 12);
static_assert(offsetof(SkiaRsSpirvStmtDesc, c) == 16);
static_assert(offsetof(SkiaRsSpirvStmtDesc, d) == 20);
static_assert(offsetof(SkiaRsSpirvStmtDesc, kind) == 24);
static_assert(offsetof(SkiaRsSpirvStmtDesc, is_empty) == 25);

static_assert(sizeof(SkiaRsSpirvElementDesc) == 88);
static_assert(offsetof(SkiaRsSpirvElementDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvElementDesc, pos) == 16);
static_assert(offsetof(SkiaRsSpirvElementDesc, layout) == 24);
static_assert(offsetof(SkiaRsSpirvElementDesc, a) == 76);
static_assert(offsetof(SkiaRsSpirvElementDesc, b) == 80);
static_assert(offsetof(SkiaRsSpirvElementDesc, kind) == 84);

static_assert(sizeof(SkiaRsSpirvSpecMappingDesc) == 24);
static_assert(offsetof(SkiaRsSpirvSpecMappingDesc, desc_ptr) == 0);
static_assert(offsetof(SkiaRsSpirvSpecMappingDesc, desc_len) == 8);
static_assert(offsetof(SkiaRsSpirvSpecMappingDesc, param_var) == 16);
static_assert(offsetof(SkiaRsSpirvSpecMappingDesc, expr_id) == 20);

// ============================================================================
// Extern "C" Declarations (implemented in skia-rs-ffi/src/sksl_spirv.rs)
// ============================================================================

using FfiWordsCallback = void (*)(void* ctx, const uint32_t* ptr, size_t word_count);
using FfiErrorCallback = void (*)(void* ctx,
                                  int32_t start_offset,
                                  int32_t end_offset,
                                  const uint8_t* msg_ptr,
                                  size_t msg_len);

extern "C" {
void* skia_rs_sksl_spirv_program_new();
void skia_rs_sksl_spirv_program_free(void* prog);
void skia_rs_sksl_spirv_set_builtins(void* prog,
                                     const SkiaRsSpirvBuiltinTypeIds* builtins,
                                     uint32_t frag_color_var,
                                     uint32_t frag_coord_var,
                                     uint32_t clockwise_var,
                                     uint32_t secondary_frag_color_var,
                                     uint32_t clockwise_decl);
uint32_t skia_rs_sksl_spirv_add_type(void* prog,
                                     const SkiaRsSpirvTypeDesc* desc,
                                     const SkiaRsSpirvFieldDesc* fields,
                                     size_t field_count);
uint32_t skia_rs_sksl_spirv_add_var(void* prog, const SkiaRsSpirvVarDesc* desc);
uint32_t skia_rs_sksl_spirv_add_func(void* prog,
                                     const SkiaRsSpirvFuncDeclDesc* desc,
                                     const uint32_t* params,
                                     size_t param_count);
uint32_t skia_rs_sksl_spirv_add_expr(void* prog,
                                     const SkiaRsSpirvExprDesc* desc,
                                     const uint32_t* children,
                                     size_t child_count,
                                     const int8_t* swizzle,
                                     size_t swizzle_count);
uint32_t skia_rs_sksl_spirv_add_stmt(void* prog,
                                     const SkiaRsSpirvStmtDesc* desc,
                                     const uint32_t* children,
                                     size_t child_count,
                                     const SkiaRsSpirvSwitchCaseDesc* cases,
                                     size_t case_count);
void skia_rs_sksl_spirv_add_element(void* prog, const SkiaRsSpirvElementDesc* desc);
void skia_rs_sksl_spirv_mark_specialized_func(void* prog, uint32_t func_id);
void skia_rs_sksl_spirv_add_func_specialization(void* prog,
                                                uint32_t func_id,
                                                const SkiaRsSpirvSpecMappingDesc* mappings,
                                                size_t mapping_count);
void skia_rs_sksl_spirv_add_specialized_call(void* prog,
                                             uint32_t call_expr_id,
                                             int32_t parent_spec_index,
                                             int32_t target_spec_index);
bool skia_rs_sksl_spirv_generate(void* prog,
                                 const SkiaRsSpirvCaps* caps,
                                 const SkiaRsSpirvSettings* settings,
                                 void* ctx,
                                 FfiWordsCallback on_words,
                                 FfiErrorCallback on_error);
}

// ============================================================================
// Thin AST Lowering Helper (pure IR serialization to Rust — zero codegen logic)
// ============================================================================

inline SkiaRsSpirvLayout pack_layout(const SkSL::Layout& l) {
    SkiaRsSpirvLayout out{};
    out.flags = l.fFlags.value();
    out.location = l.fLocation;
    out.offset = l.fOffset;
    out.binding = l.fBinding;
    out.texture = l.fTexture;
    out.sampler = l.fSampler;
    out.index = l.fIndex;
    out.set = l.fSet;
    out.builtin = l.fBuiltin;
    out.input_attachment_index = l.fInputAttachmentIndex;
    out.local_size_x = l.fLocalSizeX;
    out.local_size_y = l.fLocalSizeY;
    out.local_size_z = l.fLocalSizeZ;
    return out;
}

inline SkiaRsSpirvPosition pack_pos(SkSL::Position p) {
    if (!p.valid()) {
        return {-1, 0};
    }
    return {p.startOffset(), p.endOffset()};
}

class SpirvProgramLowerer {
public:
    SpirvProgramLowerer(const SkSL::Program& program, const SkSL::ShaderCaps* caps, void* rustProg)
            : fProgram(program)
            , fTypes(program.fContext->fTypes)
            , fCaps(caps)
            , fRustProg(rustProg) {}

    void lowerAll() {
        SkSL::Analysis::SpecializationInfo specInfo;
        SkSL::Analysis::FindFunctionsToSpecialize(
                fProgram, &specInfo, [](const SkSL::Variable& param) {
                    return param.type().isSampler() || param.type().isUnsizedArray();
                });

        this->lowerBuiltins();

        for (const SkSL::ProgramElement* e : fProgram.elements()) {
            this->lowerElement(*e);
        }

        this->lowerSpecializations(specInfo);
    }

private:
    uint32_t findBuiltinVar(const char* name) {
        if (!fProgram.fSymbols) {
            return kInvalidId;
        }
        if (const SkSL::Symbol* sym = fProgram.fSymbols->find(name)) {
            if (sym->is<SkSL::Variable>()) {
                return this->lowerVar(&sym->as<SkSL::Variable>());
            }
        }
        return kInvalidId;
    }

    void lowerBuiltins() {
        SkiaRsSpirvBuiltinTypeIds b{};
        b.void_ty = this->lowerType(fTypes.fVoid.get());
        b.bool_ty = this->lowerType(fTypes.fBool.get());
        b.bool2_ty = this->lowerType(fTypes.fBool2.get());
        b.bool3_ty = this->lowerType(fTypes.fBool3.get());
        b.bool4_ty = this->lowerType(fTypes.fBool4.get());
        b.int_ty = this->lowerType(fTypes.fInt.get());
        b.int2_ty = this->lowerType(fTypes.fInt2.get());
        b.int3_ty = this->lowerType(fTypes.fInt3.get());
        b.int4_ty = this->lowerType(fTypes.fInt4.get());
        b.short_ty = this->lowerType(fTypes.fShort.get());
        b.short2_ty = this->lowerType(fTypes.fShort2.get());
        b.short3_ty = this->lowerType(fTypes.fShort3.get());
        b.short4_ty = this->lowerType(fTypes.fShort4.get());
        b.uint_ty = this->lowerType(fTypes.fUInt.get());
        b.uint2_ty = this->lowerType(fTypes.fUInt2.get());
        b.uint3_ty = this->lowerType(fTypes.fUInt3.get());
        b.uint4_ty = this->lowerType(fTypes.fUInt4.get());
        b.ushort_ty = this->lowerType(fTypes.fUShort.get());
        b.ushort2_ty = this->lowerType(fTypes.fUShort2.get());
        b.ushort3_ty = this->lowerType(fTypes.fUShort3.get());
        b.ushort4_ty = this->lowerType(fTypes.fUShort4.get());
        b.float_ty = this->lowerType(fTypes.fFloat.get());
        b.float2_ty = this->lowerType(fTypes.fFloat2.get());
        b.float3_ty = this->lowerType(fTypes.fFloat3.get());
        b.float4_ty = this->lowerType(fTypes.fFloat4.get());
        b.half_ty = this->lowerType(fTypes.fHalf.get());
        b.half2_ty = this->lowerType(fTypes.fHalf2.get());
        b.half3_ty = this->lowerType(fTypes.fHalf3.get());
        b.half4_ty = this->lowerType(fTypes.fHalf4.get());
        b.sampler_ty = this->lowerType(fTypes.fSampler.get());
        b.atomic_uint_ty = this->lowerType(fTypes.fAtomicUInt.get());

        uint32_t fragColorVar = this->findBuiltinVar("sk_FragColor");
        uint32_t fragCoordVar = this->findBuiltinVar("sk_FragCoord");
        uint32_t clockwiseVar = this->findBuiltinVar("sk_Clockwise");
        uint32_t secondaryFragColorVar = this->findBuiltinVar("sk_SecondaryFragColor");

        uint32_t clockwiseDecl = kInvalidId;
        if (fCaps->fMustDeclareFragmentFrontFacing && fProgram.fSymbols) {
            if (const SkSL::Symbol* cw = fProgram.fSymbols->findBuiltinSymbol("sk_Clockwise")) {
                if (cw->is<SkSL::Variable>()) {
                    if (const SkSL::VarDeclaration* vd =
                                cw->as<SkSL::Variable>().varDeclaration()) {
                        clockwiseDecl = this->lowerStmt(*vd);
                    }
                }
            }
        }

        skia_rs_sksl_spirv_set_builtins(fRustProg,
                                        &b,
                                        fragColorVar,
                                        fragCoordVar,
                                        clockwiseVar,
                                        secondaryFragColorVar,
                                        clockwiseDecl);
    }

    uint32_t lowerType(const SkSL::Type* type) {
        if (const uint32_t* existing = fTypeMap.find(type)) {
            return *existing;
        }
        const SkSL::Type& resolved = type->resolve();
        uint32_t resolvedId = (&resolved != type) ? this->lowerType(&resolved) : kInvalidId;

        const SkSL::Type& comp = type->componentType();
        uint32_t compId = (&comp != type) ? this->lowerType(&comp) : kInvalidId;

        uint32_t texTypeId = type->isSampler() ? this->lowerType(&type->textureType()) : kInvalidId;

        std::vector<SkiaRsSpirvFieldDesc> fieldDescs;
        if (type->isStruct()) {
            const SkSpan<const SkSL::Field> fields = type->fields();
            fieldDescs.reserve(fields.size());
            for (const SkSL::Field& f : fields) {
                uint32_t fTypeId = this->lowerType(f.fType);
                SkiaRsSpirvFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.pos = pack_pos(f.fPosition);
                fd.layout = pack_layout(f.fLayout);
                fd.modifier_flags = f.fModifierFlags.value();
                fd.type_id = fTypeId;
                fieldDescs.push_back(fd);
            }
        }

        const bool isTexOrSampler =
                type->isSampler() || type->typeKind() == SkSL::Type::TypeKind::kTexture;
        std::string_view name = type->name();
        std::string displayName = type->displayName();
        SkiaRsSpirvTypeDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.display_name_ptr = reinterpret_cast<const uint8_t*>(displayName.data());
        desc.display_name_len = displayName.size();
        desc.pos = pack_pos(type->fPosition);
        desc.resolved_type = resolvedId;
        desc.component_type = compId;
        desc.texture_type = texTypeId;
        desc.columns = (type->isScalar() || type->isVector() || type->isMatrix() || type->isArray())
                               ? type->columns()
                               : 1;
        desc.rows = (type->isScalar() || type->isVector() || type->isMatrix()) ? type->rows() : 1;
        desc.bit_width = type->bitWidth();
        desc.dimensions = isTexOrSampler ? static_cast<int32_t>(type->dimensions())
                                         : static_cast<int32_t>(SpvDimMax);
        desc.type_kind = static_cast<int8_t>(type->typeKind());
        desc.number_kind = static_cast<int8_t>(type->numberKind());
        desc.texture_access =
                isTexOrSampler ? static_cast<int8_t>(type->textureAccess()) : 0;
        desc.is_depth = isTexOrSampler ? type->isDepth() : false;
        desc.is_arrayed_texture = isTexOrSampler ? type->isArrayedTexture() : false;
        desc.is_multisampled = isTexOrSampler ? type->isMultisampled() : false;

        uint32_t id = skia_rs_sksl_spirv_add_type(
                fRustProg, &desc, fieldDescs.data(), fieldDescs.size());
        fTypeMap.set(type, id);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable* var) {
        if (const uint32_t* existing = fVarMap.find(var)) {
            return *existing;
        }
        uint32_t typeId = this->lowerType(&var->type());
        std::string_view name = var->name();
        SkiaRsSpirvVarDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.pos = pack_pos(var->fPosition);
        desc.layout = pack_layout(var->layout());
        desc.type_id = typeId;
        desc.modifier_flags = var->modifierFlags().value();
        desc.storage = static_cast<int8_t>(var->storage());
        desc.is_builtin = var->isBuiltin();

        uint32_t id = skia_rs_sksl_spirv_add_var(fRustProg, &desc);
        fVarMap.set(var, id);
        return id;
    }

    uint32_t lowerFuncDecl(const SkSL::FunctionDeclaration* decl) {
        if (const uint32_t* existing = fFuncMap.find(decl)) {
            return *existing;
        }
        uint32_t retTypeId = this->lowerType(&decl->returnType());
        std::vector<uint32_t> paramIds;
        paramIds.reserve(decl->parameters().size());
        for (const SkSL::Variable* p : decl->parameters()) {
            paramIds.push_back(this->lowerVar(p));
        }
        std::string_view name = decl->name();
        std::string mangled = decl->mangledName();
        std::string description = decl->description();
        SkiaRsSpirvFuncDeclDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.description_ptr = reinterpret_cast<const uint8_t*>(description.data());
        desc.description_len = description.size();
        desc.pos = pack_pos(decl->fPosition);
        desc.return_type = retTypeId;
        desc.intrinsic_kind = static_cast<int8_t>(decl->intrinsicKind());
        desc.is_main = decl->isMain();
        desc.has_definition = (decl->definition() != nullptr);

        uint32_t id = skia_rs_sksl_spirv_add_func(
                fRustProg, &desc, paramIds.data(), paramIds.size());
        fFuncMap.set(decl, id);
        return id;
    }

    uint32_t lowerExpr(const SkSL::Expression& expr) {
        if (expr.is<SkSL::Setting>()) {
            return this->lowerExpr(*expr.as<SkSL::Setting>().toLiteral(*fCaps));
        }

        uint32_t exprTypeId = this->lowerType(&expr.type());
        SkiaRsSpirvExprDesc desc{};
        desc.pos = pack_pos(expr.fPosition);
        desc.expr_type = exprTypeId;
        desc.is_compile_time_constant = SkSL::Analysis::IsCompileTimeConstant(expr);
        desc.has_constant_value = (SkSL::ConstantFolder::GetConstantValueOrNull(expr) != nullptr);
        SKSL_INT ci = 0;
        if (SkSL::ConstantFolder::GetConstantInt(expr, &ci)) {
            desc.has_const_int = true;
            desc.const_int_val = ci;
        }

        std::vector<uint32_t> children;
        std::vector<int8_t> swizzleComps;
        const SkSL::FunctionCall* callStablePtr = nullptr;

        switch (expr.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const auto& b = expr.as<SkSL::BinaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Binary);
                desc.op = static_cast<uint8_t>(b.getOperator().kind());
                desc.a = this->lowerExpr(*b.left());
                desc.b = this->lowerExpr(*b.right());
                break;
            }
            case SkSL::Expression::Kind::kConstructorArrayCast: {
                const auto& c = expr.as<SkSL::ConstructorArrayCast>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorArrayCast);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorArray);
                for (const auto& arg : c.argumentSpan()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorStruct: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorStruct);
                for (const auto& arg : c.argumentSpan()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix: {
                const auto& c = expr.as<SkSL::ConstructorDiagonalMatrix>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorDiagonalMatrix);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorMatrixResize: {
                const auto& c = expr.as<SkSL::ConstructorMatrixResize>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorMatrixResize);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorScalarCast: {
                const auto& c = expr.as<SkSL::ConstructorScalarCast>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorScalarCast);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorSplat: {
                const auto& c = expr.as<SkSL::ConstructorSplat>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorSplat);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompound: {
                const auto& c = expr.as<SkSL::ConstructorCompound>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorCompound);
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompoundCast: {
                const auto& c = expr.as<SkSL::ConstructorCompoundCast>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::ConstructorCompoundCast);
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kEmpty: {
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Empty);
                break;
            }
            case SkSL::Expression::Kind::kFieldAccess: {
                const auto& f = expr.as<SkSL::FieldAccess>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::FieldAccess);
                desc.a = this->lowerExpr(*f.base());
                desc.b = static_cast<uint32_t>(f.fieldIndex());
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const auto& c = expr.as<SkSL::FunctionCall>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::FunctionCall);
                desc.a = this->lowerFuncDecl(&c.function());
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                callStablePtr = c.stablePointer();
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const auto& l = expr.as<SkSL::Literal>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Literal);
                desc.double_val = l.value();
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const auto& p = expr.as<SkSL::PrefixExpression>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Prefix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const auto& p = expr.as<SkSL::PostfixExpression>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Postfix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const auto& sw = expr.as<SkSL::Swizzle>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Swizzle);
                desc.a = this->lowerExpr(*sw.base());
                swizzleComps.reserve(sw.components().size());
                for (int8_t comp : sw.components()) {
                    swizzleComps.push_back(comp);
                }
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const auto& ref = expr.as<SkSL::VariableReference>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::VariableReference);
                desc.a = this->lowerVar(ref.variable());
                const SkSL::Expression* cv = SkSL::ConstantFolder::GetConstantValueOrNull(ref);
                desc.b = (cv && cv != &expr) ? this->lowerExpr(*cv) : kInvalidId;
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const auto& t = expr.as<SkSL::TernaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Ternary);
                desc.a = this->lowerExpr(*t.test());
                desc.b = this->lowerExpr(*t.ifTrue());
                desc.c = this->lowerExpr(*t.ifFalse());
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const auto& idx = expr.as<SkSL::IndexExpression>();
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Index);
                desc.a = this->lowerExpr(*idx.base());
                desc.b = this->lowerExpr(*idx.index());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported expression: %s", expr.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiSpirvExprKind::Empty);
                break;
        }

        uint32_t id = skia_rs_sksl_spirv_add_expr(fRustProg,
                                                  &desc,
                                                  children.data(),
                                                  children.size(),
                                                  swizzleComps.data(),
                                                  swizzleComps.size());
        if (callStablePtr) {
            fCallMap.set(callStablePtr, id);
        }
        return id;
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsSpirvStmtDesc desc{};
        desc.pos = pack_pos(s.position());
        desc.is_empty = s.isEmpty();

        std::vector<uint32_t> children;
        std::vector<SkiaRsSpirvSwitchCaseDesc> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kNop:
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Nop);
                break;
            case SkSL::Statement::Kind::kBlock: {
                const auto& b = s.as<SkSL::Block>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Block);
                children.reserve(b.children().size());
                for (const auto& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const auto& e = s.as<SkSL::ExpressionStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Expression);
                desc.a = this->lowerExpr(*e.expression());
                break;
            }
            case SkSL::Statement::Kind::kReturn: {
                const auto& r = s.as<SkSL::ReturnStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Return);
                desc.a = r.expression() ? this->lowerExpr(*r.expression()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const auto& vd = s.as<SkSL::VarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::VarDeclaration);
                desc.a = this->lowerVar(vd.var());
                desc.b = vd.value() ? this->lowerExpr(*vd.value()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const auto& stmt = s.as<SkSL::IfStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::If);
                desc.a = this->lowerExpr(*stmt.test());
                desc.b = this->lowerStmt(*stmt.ifTrue());
                desc.c = stmt.ifFalse() ? this->lowerStmt(*stmt.ifFalse()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::For);
                desc.a = f.initializer() ? this->lowerStmt(*f.initializer()) : kInvalidId;
                desc.b = f.test() ? this->lowerExpr(*f.test()) : kInvalidId;
                desc.c = f.next() ? this->lowerExpr(*f.next()) : kInvalidId;
                desc.d = this->lowerStmt(*f.statement());
                break;
            }
            case SkSL::Statement::Kind::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Do);
                desc.a = this->lowerStmt(*d.statement());
                desc.b = this->lowerExpr(*d.test());
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Switch);
                desc.a = this->lowerExpr(*sw.value());
                cases.reserve(sw.cases().size());
                for (const auto& stmt : sw.cases()) {
                    const auto& c = stmt->as<SkSL::SwitchCase>();
                    SkiaRsSpirvSwitchCaseDesc cd{};
                    cd.is_default = c.isDefault();
                    cd.value = c.isDefault() ? 0 : c.value();
                    cd.stmt = this->lowerStmt(*c.statement());
                    cases.push_back(cd);
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Break);
                break;
            case SkSL::Statement::Kind::kContinue:
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Continue);
                break;
            case SkSL::Statement::Kind::kDiscard:
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Discard);
                break;
            default:
                SkDEBUGFAILF("unsupported statement: %s", s.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiSpirvStmtKind::Nop);
                break;
        }

        return skia_rs_sksl_spirv_add_stmt(fRustProg,
                                           &desc,
                                           children.data(),
                                           children.size(),
                                           cases.data(),
                                           cases.size());
    }

    void lowerElement(const SkSL::ProgramElement& e) {
        SkiaRsSpirvElementDesc desc{};
        desc.pos = pack_pos(e.position());

        switch (e.kind()) {
            case SkSL::ProgramElement::Kind::kExtension: {
                const auto& ext = e.as<SkSL::Extension>();
                std::string_view name = ext.name();
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::Extension);
                desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.name_len = name.size();
                break;
            }
            case SkSL::ProgramElement::Kind::kFunction: {
                const auto& fn = e.as<SkSL::FunctionDefinition>();
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::Function);
                desc.a = this->lowerFuncDecl(&fn.declaration());
                desc.b = this->lowerStmt(*fn.body());
                break;
            }
            case SkSL::ProgramElement::Kind::kGlobalVar: {
                const auto& gv = e.as<SkSL::GlobalVarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::GlobalVar);
                desc.a = this->lowerStmt(gv.varDeclaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kInterfaceBlock: {
                const auto& intf = e.as<SkSL::InterfaceBlock>();
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::InterfaceBlock);
                desc.a = this->lowerVar(intf.var());
                break;
            }
            case SkSL::ProgramElement::Kind::kModifiers: {
                const auto& m = e.as<SkSL::ModifiersDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::Modifiers);
                desc.layout = pack_layout(m.layout());
                break;
            }
            default:
                desc.kind = static_cast<uint8_t>(FfiSpirvElementKind::Other);
                break;
        }
        skia_rs_sksl_spirv_add_element(fRustProg, &desc);
    }

    void lowerSpecializations(const SkSL::Analysis::SpecializationInfo& specInfo) {
        specInfo.fSpecializationMap.foreach(
                [&](const SkSL::FunctionDeclaration* funcDecl,
                    const SkSL::Analysis::Specializations& specs) {
                    uint32_t funcId = this->lowerFuncDecl(funcDecl);
                    skia_rs_sksl_spirv_mark_specialized_func(fRustProg, funcId);
                    for (int specIdx = 0; specIdx < specs.size(); ++specIdx) {
                        std::vector<std::string> ownedDescs;
                        std::vector<uint32_t> paramVars;
                        std::vector<uint32_t> exprIds;
                        SkSL::Analysis::GetParameterMappingsForFunction(
                                *funcDecl,
                                specInfo,
                                specIdx,
                                [&](int,
                                    const SkSL::Variable* param,
                                    const SkSL::Expression* expr) {
                                    paramVars.push_back(this->lowerVar(param));
                                    exprIds.push_back(this->lowerExpr(*expr));
                                    ownedDescs.push_back(expr->description());
                                });
                        std::vector<SkiaRsSpirvSpecMappingDesc> descs;
                        descs.reserve(paramVars.size());
                        for (size_t i = 0; i < paramVars.size(); ++i) {
                            SkiaRsSpirvSpecMappingDesc md{};
                            md.desc_ptr = reinterpret_cast<const uint8_t*>(ownedDescs[i].data());
                            md.desc_len = ownedDescs[i].size();
                            md.param_var = paramVars[i];
                            md.expr_id = exprIds[i];
                            descs.push_back(md);
                        }
                        skia_rs_sksl_spirv_add_func_specialization(
                                fRustProg, funcId, descs.data(), descs.size());
                    }
                });

        specInfo.fSpecializedCallMap.foreach(
                [&](const SkSL::Analysis::SpecializedCallKey& callKey,
                    SkSL::Analysis::SpecializationIndex targetSpecIdx) {
                    if (const uint32_t* exprId = fCallMap.find(callKey.fStablePointer)) {
                        skia_rs_sksl_spirv_add_specialized_call(
                                fRustProg,
                                *exprId,
                                callKey.fParentSpecializationIndex,
                                targetSpecIdx);
                    }
                });
    }

    const SkSL::Program& fProgram;
    const SkSL::BuiltinTypes& fTypes;
    const SkSL::ShaderCaps* fCaps;
    void* fRustProg;

    skia_private::THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    skia_private::THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    skia_private::THashMap<const SkSL::FunctionDeclaration*, uint32_t> fFuncMap;
    skia_private::THashMap<const SkSL::FunctionCall*, uint32_t> fCallMap;
};

struct SpirvCallbackCtx {
    std::vector<uint32_t>* out;
    SkSL::ErrorReporter* errors;
};

void spirv_on_words(void* ctx, const uint32_t* ptr, size_t word_count) {
    auto* c = static_cast<SpirvCallbackCtx*>(ctx);
    if (word_count > 0 && ptr != nullptr) {
        c->out->assign(ptr, ptr + word_count);
    }
}

void spirv_on_error(void* ctx,
                    int32_t start_offset,
                    int32_t end_offset,
                    const uint8_t* msg_ptr,
                    size_t msg_len) {
    auto* c = static_cast<SpirvCallbackCtx*>(ctx);
    SkSL::Position pos =
            start_offset < 0 ? SkSL::Position() : SkSL::Position::Range(start_offset, end_offset);
    c->errors->error(pos, std::string_view(reinterpret_cast<const char*>(msg_ptr), msg_len));
}

}  // namespace

namespace SkSL {

bool ToSPIRV(Program& program,
             const ShaderCaps* caps,
             OutputStream& out,
             ValidateSPIRVProc validateSPIRV) {
    std::vector<uint32_t> buffer;
    if (!ToSPIRV(program, caps, &buffer, validateSPIRV)) {
        return false;
    }
    out.write(buffer.data(), buffer.size() * sizeof(uint32_t));
    return true;
}

bool ToSPIRV(Program& program,
             const ShaderCaps* caps,
             std::vector<uint32_t>* out,
             ValidateSPIRVProc validateSPIRV) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToSPIRV");
    SkASSERT(caps != nullptr);

    out->clear();
    program.fContext->fErrors->setSource(*program.fSource);
    SkASSERT(!program.fContext->fErrors->errorCount());

    void* rustProg = skia_rs_sksl_spirv_program_new();
    SpirvProgramLowerer lowerer(program, caps, rustProg);
    lowerer.lowerAll();

    SkiaRsSpirvCaps ffiCaps{};
    ffiCaps.force_std430_array_layout = caps->fForceStd430ArrayLayout;
    ffiCaps.subgroup_support = caps->fSubgroupSupport;
    ffiCaps.cannot_use_relaxed_precision_on_image_sample =
            caps->fCannotUseRelaxedPrecisionOnImageSample;
    ffiCaps.dual_source_blending_support = caps->fDualSourceBlendingSupport;
    ffiCaps.rewrite_matrix_vector_multiply = caps->fRewriteMatrixVectorMultiply;
    ffiCaps.must_declare_fragment_front_facing = caps->fMustDeclareFragmentFrontFacing;
    ffiCaps.subgroup_maximal_reconvergence = caps->fSubgroupMaximalReconvergence;

    const ProgramSettings& s = program.fConfig->fSettings;
    SkiaRsSpirvSettings ffiSettings{};
    ffiSettings.rt_flip_offset = s.fRTFlipOffset;
    ffiSettings.rt_flip_binding = s.fRTFlipBinding;
    ffiSettings.rt_flip_set = s.fRTFlipSet;
    ffiSettings.default_uniform_set = s.fDefaultUniformSet;
    ffiSettings.default_uniform_binding = s.fDefaultUniformBinding;
    ffiSettings.kind = static_cast<int8_t>(program.fConfig->fKind);
    ffiSettings.rt_flip_uniform = program.fInterface.fRTFlipUniform;
    ffiSettings.force_high_precision = s.fForceHighPrecision;
    ffiSettings.sharpen_textures = s.fSharpenTextures;
    ffiSettings.force_no_rt_flip = s.fForceNoRTFlip;
    ffiSettings.use_vulkan_push_constants_for_ganesh_rt_adjust =
            s.fUseVulkanPushConstantsForGaneshRTAdjust;

    SpirvCallbackCtx cbCtx{out, program.fContext->fErrors};
    skia_rs_sksl_spirv_generate(
            rustProg, &ffiCaps, &ffiSettings, &cbCtx, spirv_on_words, spirv_on_error);
    skia_rs_sksl_spirv_program_free(rustProg);

    bool result = program.fContext->fErrors->errorCount() == 0;

    if (validateSPIRV) {
        if (result && program.fConfig->fSettings.fValidateSPIRV) {
            result = validateSPIRV(*program.fContext->fErrors, *out);
        }
    }

    program.fContext->fErrors->setSource(std::string_view());

    return result;
}

}  // namespace SkSL
