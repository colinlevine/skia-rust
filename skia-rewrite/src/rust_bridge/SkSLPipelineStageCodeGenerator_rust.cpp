/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.8 C++/Rust FFI bridge (Part 2 of 2 — `skia_sksl_pipeline_sources`):
// Replaces:
//   src/sksl/codegen/SkSLPipelineStageCodeGenerator.cpp
//
// All PipelineStage code generation logic (callback dispatch, mangling, uniform/global/
// struct/function declarations, child effect specialization, main parameter substitution
// and shadowing resolution, sRGB conversions, expression/statement formatting) lives in
// `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-glsl`.

#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkTHash.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLChildCall.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/spirv.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

constexpr uint32_t kInvalidId = std::numeric_limits<uint32_t>::max();

// ============================================================================
// Shared #[repr(C)] FFI Structs (verified below with compile-time static_asserts)
// ============================================================================

struct SkiaRsLayout {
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

struct SkiaRsPosition {
    int32_t start_offset;
    int32_t end_offset;
};

struct SkiaRsFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsLayout layout;
    int32_t modifier_flags;
    uint32_t type_id;
    uint32_t _pad;
};

struct SkiaRsTypeDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* display_name_ptr;
    size_t display_name_len;
    uint32_t resolved_type;
    uint32_t component_type;
    int32_t columns;
    int32_t rows;
    int32_t dimensions;
    int8_t type_kind;
    int8_t number_kind;
    uint8_t builtin_tag;
    bool is_effect_child;
    bool is_opaque;
    uint8_t _pad[7];
};

struct SkiaRsVarDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    SkiaRsLayout layout;
    uint32_t type_id;
    int32_t modifier_flags;
    bool is_builtin;
    uint8_t _pad[3];
};

struct SkiaRsFuncDeclDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    uint32_t return_type;
    int32_t modifier_flags;
    uint32_t main_coords_param;
    uint32_t main_input_color_param;
    uint32_t main_dest_color_param;
    int8_t module_type;
    int8_t intrinsic_kind;
    bool is_main;
    uint8_t _pad;
};

struct SkiaRsExprDesc {
    const uint8_t* text_ptr;
    size_t text_len;
    int64_t int_val;
    float float_val;
    uint32_t expr_type;
    uint32_t aux_type_or_func;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    SkiaRsPosition pos;
    uint8_t kind;
    uint8_t op;
    int8_t owner_kind;
    bool flag;
    uint8_t _pad[4];
};

struct SkiaRsSwitchCaseDesc {
    int64_t value;
    uint32_t stmt;
    bool is_default;
    uint8_t _pad[3];
};

struct SkiaRsStmtDesc {
    size_t opaque_decl_ptr;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    uint32_t d;
    int32_t array_size;
    SkiaRsPosition pos;
    uint8_t kind;
    bool is_empty;
    bool flag;
    uint8_t _pad;
};

struct SkiaRsElementDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* instance_ptr;
    size_t instance_len;
    SkiaRsLayout layout;
    uint32_t a;
    uint32_t b;
    int32_t modifier_flags;
    int32_t array_size;
    uint8_t kind;
    uint8_t _pad[3];
};

struct SkiaRsSpecParamMapping {
    const uint8_t* expr_desc_ptr;
    size_t expr_desc_len;
    uint32_t param_var;
    uint32_t target_var;
};

struct SkiaRsPipelineStageConfig {
    const uint8_t* sample_coords_ptr;
    size_t sample_coords_len;
    const uint8_t* input_color_ptr;
    size_t input_color_len;
    const uint8_t* dest_color_ptr;
    size_t dest_color_len;
    int8_t program_kind;
    uint8_t _pad[7];
};

using FfiReturnStringReceiver = void (*)(void* ret_ctx, const uint8_t* ptr, size_t len);

struct SkiaRsPipelineStageCallbacks {
    void* ctx;
    void (*get_main_name)(void* ctx, void* ret_ctx, FfiReturnStringReceiver on_ret);
    void (*get_mangled_name)(void* ctx,
                             const uint8_t* name_ptr,
                             size_t name_len,
                             void* ret_ctx,
                             FfiReturnStringReceiver on_ret);
    void (*define_function)(void* ctx,
                            const uint8_t* decl_ptr,
                            size_t decl_len,
                            const uint8_t* body_ptr,
                            size_t body_len,
                            bool is_main);
    void (*declare_function)(void* ctx, const uint8_t* decl_ptr, size_t decl_len);
    void (*define_struct)(void* ctx, const uint8_t* def_ptr, size_t def_len);
    void (*declare_global)(void* ctx, const uint8_t* decl_ptr, size_t decl_len);
    void (*declare_uniform)(void* ctx,
                            size_t opaque_decl_ptr,
                            void* ret_ctx,
                            FfiReturnStringReceiver on_ret);
    void (*sample_shader)(void* ctx,
                          int32_t index,
                          const uint8_t* coords_ptr,
                          size_t coords_len,
                          void* ret_ctx,
                          FfiReturnStringReceiver on_ret);
    void (*sample_color_filter)(void* ctx,
                                int32_t index,
                                const uint8_t* color_ptr,
                                size_t color_len,
                                void* ret_ctx,
                                FfiReturnStringReceiver on_ret);
    void (*sample_blender)(void* ctx,
                           int32_t index,
                           const uint8_t* src_ptr,
                           size_t src_len,
                           const uint8_t* dst_ptr,
                           size_t dst_len,
                           void* ret_ctx,
                           FfiReturnStringReceiver on_ret);
    void (*to_linear_srgb)(void* ctx,
                           const uint8_t* color_ptr,
                           size_t color_len,
                           void* ret_ctx,
                           FfiReturnStringReceiver on_ret);
    void (*from_linear_srgb)(void* ctx,
                             const uint8_t* color_ptr,
                             size_t color_len,
                             void* ret_ctx,
                             FfiReturnStringReceiver on_ret);
};

enum class FfiExprKind : uint8_t {
    Binary = 0,
    ChildCall = 1,
    ConstructorArrayCast = 2,
    ConstructorCompound = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorAny = 5,
    ConstructorCast = 6,
    Empty = 7,
    FieldAccess = 8,
    FunctionCall = 9,
    Index = 10,
    LiteralBool = 11,
    LiteralInt = 12,
    LiteralFloat = 13,
    Postfix = 14,
    Prefix = 15,
    Setting = 16,
    Swizzle = 17,
    Ternary = 18,
    VariableReference = 19,
};

enum class FfiStmtKind : uint8_t {
    Block = 0,
    Break = 1,
    Continue = 2,
    Discard = 3,
    Do = 4,
    Expression = 5,
    For = 6,
    If = 7,
    Nop = 8,
    Return = 9,
    Switch = 10,
    VarDeclaration = 11,
};

enum class FfiElementKind : uint8_t {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
};

// ============================================================================
// Mandatory Compile-Time static_asserts Verifying Every Shared Enum & Struct
// ============================================================================

static_assert(sizeof(SkSL::ProgramKind) == 1);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeColorFilter) == 5);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeShader) == 6);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeBlender) == 7);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshVertex) == 11);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshFragment) == 12);

static_assert(sizeof(SkSL::ModuleType) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::program) == 0);
static_assert(static_cast<int8_t>(SkSL::ModuleType::unknown) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_shared) == 2);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_rt_shader) == 7);

static_assert(sizeof(SkSL::OperatorKind) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUS) == 0);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::COMMA) == 34);

static_assert(sizeof(SkSL::OperatorPrecedence) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kParentheses) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kSequence) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kStatement) == 18);

static_assert(sizeof(SkSL::IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_fromLinearSrgb_IntrinsicKind) == 39);
static_assert(static_cast<int8_t>(SkSL::k_toLinearSrgb_IntrinsicKind) == 106);

static_assert(sizeof(SkSL::Type::TypeKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kArray) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kColorFilter) == 13);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kShader) == 14);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kBlender) == 15);

static_assert(sizeof(SkSL::Type::NumberKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(sizeof(SkSL::FieldAccess::OwnerKind) == 1);
static_assert(static_cast<int8_t>(SkSL::FieldAccess::OwnerKind::kDefault) == 0);
static_assert(static_cast<int8_t>(SkSL::FieldAccess::OwnerKind::kAnonymousInterfaceBlock) == 1);

static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kInline) == (1 << 17));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

static_assert(SkSL::Analysis::kUnspecialized == -1);

// Struct size and field offset static_asserts
static_assert(sizeof(SkiaRsLayout) == 52);
static_assert(sizeof(SkiaRsPosition) == 8);
static_assert(sizeof(SkiaRsFieldDesc) == 80);
static_assert(sizeof(SkiaRsTypeDesc) == 64);
static_assert(sizeof(SkiaRsVarDesc) == 96);
static_assert(sizeof(SkiaRsFuncDeclDesc) == 56);
static_assert(sizeof(SkiaRsExprDesc) == 64);
static_assert(sizeof(SkiaRsSwitchCaseDesc) == 16);
static_assert(sizeof(SkiaRsStmtDesc) == 40);
static_assert(sizeof(SkiaRsElementDesc) == 104);

static_assert(sizeof(SkiaRsSpecParamMapping) == 24);
static_assert(offsetof(SkiaRsSpecParamMapping, expr_desc_ptr) == 0);
static_assert(offsetof(SkiaRsSpecParamMapping, expr_desc_len) == 8);
static_assert(offsetof(SkiaRsSpecParamMapping, param_var) == 16);
static_assert(offsetof(SkiaRsSpecParamMapping, target_var) == 20);

static_assert(sizeof(SkiaRsPipelineStageConfig) == 56);
static_assert(offsetof(SkiaRsPipelineStageConfig, sample_coords_ptr) == 0);
static_assert(offsetof(SkiaRsPipelineStageConfig, sample_coords_len) == 8);
static_assert(offsetof(SkiaRsPipelineStageConfig, input_color_ptr) == 16);
static_assert(offsetof(SkiaRsPipelineStageConfig, input_color_len) == 24);
static_assert(offsetof(SkiaRsPipelineStageConfig, dest_color_ptr) == 32);
static_assert(offsetof(SkiaRsPipelineStageConfig, dest_color_len) == 40);
static_assert(offsetof(SkiaRsPipelineStageConfig, program_kind) == 48);

static_assert(sizeof(SkiaRsPipelineStageCallbacks) == 13 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, ctx) == 0);
static_assert(offsetof(SkiaRsPipelineStageCallbacks, get_main_name) == 1 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, get_mangled_name) == 2 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, define_function) == 3 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, declare_function) == 4 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, define_struct) == 5 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, declare_global) == 6 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, declare_uniform) == 7 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, sample_shader) == 8 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, sample_color_filter) == 9 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, sample_blender) == 10 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, to_linear_srgb) == 11 * sizeof(void*));
static_assert(offsetof(SkiaRsPipelineStageCallbacks, from_linear_srgb) == 12 * sizeof(void*));

// ============================================================================
// Extern "C" Declarations (implemented in skia-rs-ffi/src/sksl_glsl.rs)
// ============================================================================

extern "C" {
void* skia_rs_sksl_glsl_program_new();
void skia_rs_sksl_glsl_program_free(void* prog);
uint32_t skia_rs_sksl_glsl_add_type(void* prog,
                                    const SkiaRsTypeDesc* desc,
                                    const SkiaRsFieldDesc* fields,
                                    size_t field_count);
uint32_t skia_rs_sksl_glsl_add_var(void* prog, const SkiaRsVarDesc* desc);
uint32_t skia_rs_sksl_glsl_add_func(void* prog,
                                    const SkiaRsFuncDeclDesc* desc,
                                    const uint32_t* params,
                                    size_t param_count);
uint32_t skia_rs_sksl_glsl_add_expr(void* prog,
                                    const SkiaRsExprDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const int8_t* swizzle,
                                    size_t swizzle_count);
uint32_t skia_rs_sksl_glsl_add_stmt(void* prog,
                                    const SkiaRsStmtDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const SkiaRsSwitchCaseDesc* cases,
                                    size_t case_count);
uint32_t skia_rs_sksl_glsl_add_element(void* prog,
                                       const SkiaRsElementDesc* desc,
                                       const uint32_t* body_children,
                                       size_t body_count,
                                       bool is_shared);
void skia_rs_sksl_stage_add_usage_var_name(void* prog, const uint8_t* ptr, size_t len);
void skia_rs_sksl_stage_register_specialized_func(void* prog, uint32_t func_id);
void skia_rs_sksl_stage_add_specialization_entry(void* prog,
                                                 uint32_t func_id,
                                                 const SkiaRsSpecParamMapping* mappings,
                                                 size_t count);
void skia_rs_sksl_stage_add_call_specialization(void* prog,
                                                uint32_t call_site_id,
                                                int32_t parent_spec_index,
                                                int32_t target_spec_index);
void skia_rs_sksl_stage_convert(const void* prog,
                                const SkiaRsPipelineStageConfig* cfg,
                                const SkiaRsPipelineStageCallbacks* cbs);
}

// ============================================================================
// Thin AST Lowering & Callback Trampolines
// ============================================================================

inline SkiaRsLayout pack_layout(const SkSL::Layout& l) {
    SkiaRsLayout out{};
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

inline SkiaRsPosition pack_pos(SkSL::Position p) {
    if (!p.valid()) {
        return {-1, 0};
    }
    return {p.startOffset(), p.endOffset()};
}

inline void pack_cstr(const char* s, const uint8_t*& ptr, size_t& len) {
    if (s == nullptr) {
        ptr = nullptr;
        len = 0;
    } else {
        ptr = reinterpret_cast<const uint8_t*>(s);
        len = std::strlen(s);
    }
}

class StageProgramLowerer {
public:
    StageProgramLowerer(const SkSL::Program& program, void* rustProg)
            : fProgram(program), fRustProg(rustProg) {}

    void lowerAll(const SkSL::Analysis::SpecializationInfo& specInfo) {
        for (const SkSL::ProgramElement* e : fProgram.fSharedElements) {
            this->lowerElement(*e, /*isShared=*/true);
        }
        for (const std::unique_ptr<SkSL::ProgramElement>& e : fProgram.fOwnedElements) {
            this->lowerElement(*e, /*isShared=*/false);
        }

        if (const SkSL::ProgramUsage* usage = fProgram.usage()) {
            for (const auto& [var, counts] : usage->fVariableCounts) {
                if (counts.fVarExists) {
                    std::string_view n = var->name();
                    skia_rs_sksl_stage_add_usage_var_name(
                            fRustProg, reinterpret_cast<const uint8_t*>(n.data()), n.size());
                }
            }
        }

        // Transfer specialization map in exact parameter order.
        for (const auto& [declPtr, specs] : specInfo.fSpecializationMap) {
            uint32_t funcId = this->lowerFuncDecl(declPtr);
            skia_rs_sksl_stage_register_specialized_func(fRustProg, funcId);
            for (int specIdx = 0; specIdx < specs.size(); ++specIdx) {
                std::vector<std::string> exprDescs;
                std::vector<uint32_t> paramVars;
                std::vector<uint32_t> targetVars;
                SkSL::Analysis::GetParameterMappingsForFunction(
                        *declPtr,
                        specInfo,
                        specIdx,
                        [&](int, const SkSL::Variable* param, const SkSL::Expression* expr) {
                            paramVars.push_back(this->lowerVar(param));
                            uint32_t targetId =
                                    expr->is<SkSL::VariableReference>()
                                            ? this->lowerVar(
                                                      expr->as<SkSL::VariableReference>().variable())
                                            : kInvalidId;
                            targetVars.push_back(targetId);
                            exprDescs.push_back(expr->description());
                        });
                std::vector<SkiaRsSpecParamMapping> mappings;
                mappings.reserve(exprDescs.size());
                for (size_t i = 0; i < exprDescs.size(); ++i) {
                    SkiaRsSpecParamMapping m{};
                    m.expr_desc_ptr = reinterpret_cast<const uint8_t*>(exprDescs[i].data());
                    m.expr_desc_len = exprDescs[i].size();
                    m.param_var = paramVars[i];
                    m.target_var = targetVars[i];
                    mappings.push_back(m);
                }
                skia_rs_sksl_stage_add_specialization_entry(
                        fRustProg, funcId, mappings.data(), mappings.size());
            }
        }

        for (const auto& [callKey, targetSpecIdx] : specInfo.fSpecializedCallMap) {
            if (const uint32_t* siteId = fCallSiteMap.find(callKey.fStablePointer)) {
                skia_rs_sksl_stage_add_call_specialization(
                        fRustProg, *siteId, callKey.fParentSpecializationIndex, targetSpecIdx);
            }
        }
    }

private:
    uint32_t lowerType(const SkSL::Type* type) {
        if (const uint32_t* existing = fTypeMap.find(type)) {
            return *existing;
        }
        const SkSL::Type& resolved = type->resolve().scalarTypeForLiteral();
        uint32_t resolvedId = (&resolved != type) ? this->lowerType(&resolved) : kInvalidId;

        const SkSL::Type& comp = type->componentType();
        uint32_t compId = (&comp != type) ? this->lowerType(&comp) : kInvalidId;

        std::vector<SkiaRsFieldDesc> fieldDescs;
        if (type->isStruct()) {
            const SkSpan<const SkSL::Field> fields = type->fields();
            fieldDescs.reserve(fields.size());
            for (const SkSL::Field& f : fields) {
                uint32_t fTypeId = this->lowerType(f.fType);
                SkiaRsFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.layout = pack_layout(f.fLayout);
                fd.modifier_flags = f.fModifierFlags.value();
                fd.type_id = fTypeId;
                fieldDescs.push_back(fd);
            }
        }

        std::string_view name = type->name();
        std::string displayName = type->displayName();
        SkiaRsTypeDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.display_name_ptr = reinterpret_cast<const uint8_t*>(displayName.data());
        desc.display_name_len = displayName.size();
        desc.resolved_type = resolvedId;
        desc.component_type = compId;
        desc.columns = (type->isScalar() || type->isVector() || type->isMatrix() || type->isArray())
                               ? type->columns()
                               : 1;
        desc.rows = (type->isScalar() || type->isVector() || type->isMatrix()) ? type->rows() : 1;
        desc.dimensions = (type->isSampler() || type->typeKind() == SkSL::Type::TypeKind::kTexture)
                                  ? static_cast<int32_t>(type->dimensions())
                                  : static_cast<int32_t>(SpvDimMax);
        desc.type_kind = static_cast<int8_t>(type->typeKind());
        desc.number_kind = static_cast<int8_t>(type->numberKind());
        desc.builtin_tag = 0;
        desc.is_effect_child = type->isEffectChild();
        desc.is_opaque = type->isOpaque();

        uint32_t id = skia_rs_sksl_glsl_add_type(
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
        std::string mangled = std::string(var->mangledName());
        SkiaRsVarDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.layout = pack_layout(var->layout());
        desc.type_id = typeId;
        desc.modifier_flags = var->modifierFlags().value();
        desc.is_builtin = var->isBuiltin();

        uint32_t id = skia_rs_sksl_glsl_add_var(fRustProg, &desc);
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

        const SkSL::Variable* coordsParam = decl->getMainCoordsParameter();
        const SkSL::Variable* inColorParam = decl->getMainInputColorParameter();
        const SkSL::Variable* dstColorParam = decl->getMainDestColorParameter();

        std::string_view name = decl->name();
        std::string mangled = decl->mangledName();
        SkiaRsFuncDeclDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.return_type = retTypeId;
        desc.modifier_flags = decl->modifierFlags().value();
        desc.main_coords_param = coordsParam ? this->lowerVar(coordsParam) : kInvalidId;
        desc.main_input_color_param = inColorParam ? this->lowerVar(inColorParam) : kInvalidId;
        desc.main_dest_color_param = dstColorParam ? this->lowerVar(dstColorParam) : kInvalidId;
        desc.module_type = static_cast<int8_t>(decl->moduleType());
        desc.intrinsic_kind = static_cast<int8_t>(decl->intrinsicKind());
        desc.is_main = decl->isMain();

        uint32_t id = skia_rs_sksl_glsl_add_func(
                fRustProg, &desc, paramIds.data(), paramIds.size());
        fFuncMap.set(decl, id);
        return id;
    }

    uint32_t lowerExpr(const SkSL::Expression& expr) {
        uint32_t exprTypeId = this->lowerType(&expr.type());
        SkiaRsExprDesc desc{};
        desc.expr_type = exprTypeId;
        desc.pos = pack_pos(expr.position());

        std::vector<uint32_t> children;
        std::vector<int8_t> swizzleComps;

        switch (expr.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const auto& b = expr.as<SkSL::BinaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Binary);
                desc.op = static_cast<uint8_t>(b.getOperator().kind());
                desc.a = this->lowerExpr(*b.left());
                desc.b = this->lowerExpr(*b.right());
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const auto& l = expr.as<SkSL::Literal>();
                if (l.type().isBoolean()) {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralBool);
                    desc.int_val = l.boolValue() ? 1 : 0;
                } else if (l.type().isInteger()) {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralInt);
                    desc.int_val = l.intValue();
                } else {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralFloat);
                    desc.float_val = l.floatValue();
                }
                break;
            }
            case SkSL::Expression::Kind::kSetting: {
                const auto& s = expr.as<SkSL::Setting>();
                std::string_view name = s.name();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Setting);
                desc.text_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.text_len = name.size();
                break;
            }
            case SkSL::Expression::Kind::kChildCall: {
                const auto& c = expr.as<SkSL::ChildCall>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ChildCall);
                desc.aux_type_or_func = this->lowerVar(&c.child());
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray:
            case SkSL::Expression::Kind::kConstructorArrayCast:
            case SkSL::Expression::Kind::kConstructorCompound:
            case SkSL::Expression::Kind::kConstructorCompoundCast:
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix:
            case SkSL::Expression::Kind::kConstructorMatrixResize:
            case SkSL::Expression::Kind::kConstructorScalarCast:
            case SkSL::Expression::Kind::kConstructorSplat:
            case SkSL::Expression::Kind::kConstructorStruct: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorAny);
                desc.aux_type_or_func = this->lowerType(&c.type());
                auto span = c.argumentSpan();
                children.reserve(span.size());
                for (const auto& arg : span) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kEmpty: {
                desc.kind = static_cast<uint8_t>(FfiExprKind::Empty);
                break;
            }
            case SkSL::Expression::Kind::kFieldAccess: {
                const auto& f = expr.as<SkSL::FieldAccess>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::FieldAccess);
                desc.a = this->lowerExpr(*f.base());
                desc.b = static_cast<uint32_t>(f.fieldIndex());
                desc.owner_kind = static_cast<int8_t>(f.ownerKind());
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const auto& c = expr.as<SkSL::FunctionCall>();
                uint32_t siteId = fNextCallSiteId++;
                fCallSiteMap.set(c.stablePointer(), siteId);
                desc.kind = static_cast<uint8_t>(FfiExprKind::FunctionCall);
                desc.aux_type_or_func = this->lowerFuncDecl(&c.function());
                desc.a = siteId;
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const auto& p = expr.as<SkSL::PrefixExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Prefix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const auto& p = expr.as<SkSL::PostfixExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Postfix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const auto& sw = expr.as<SkSL::Swizzle>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Swizzle);
                desc.a = this->lowerExpr(*sw.base());
                swizzleComps.reserve(sw.components().size());
                for (int8_t comp : sw.components()) {
                    swizzleComps.push_back(comp);
                }
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const auto& ref = expr.as<SkSL::VariableReference>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::VariableReference);
                desc.aux_type_or_func = this->lowerVar(ref.variable());
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const auto& t = expr.as<SkSL::TernaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Ternary);
                desc.a = this->lowerExpr(*t.test());
                desc.b = this->lowerExpr(*t.ifTrue());
                desc.c = this->lowerExpr(*t.ifFalse());
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const auto& idx = expr.as<SkSL::IndexExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Index);
                desc.a = this->lowerExpr(*idx.base());
                desc.b = this->lowerExpr(*idx.index());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported expression: %s", expr.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiExprKind::Empty);
                break;
        }

        return skia_rs_sksl_glsl_add_expr(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          swizzleComps.data(),
                                          swizzleComps.size());
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsStmtDesc desc{};
        desc.is_empty = s.isEmpty();
        desc.pos = pack_pos(s.position());

        std::vector<uint32_t> children;
        std::vector<SkiaRsSwitchCaseDesc> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const auto& b = s.as<SkSL::Block>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Block);
                desc.flag = b.isScope();
                children.reserve(b.children().size());
                for (const auto& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Break);
                break;
            case SkSL::Statement::Kind::kContinue:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Continue);
                break;
            case SkSL::Statement::Kind::kExpression: {
                const auto& e = s.as<SkSL::ExpressionStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Expression);
                desc.a = this->lowerExpr(*e.expression());
                desc.flag = true;
                break;
            }
            case SkSL::Statement::Kind::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Do);
                desc.a = this->lowerStmt(*d.statement());
                desc.b = this->lowerExpr(*d.test());
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::For);
                desc.a = f.initializer() ? this->lowerStmt(*f.initializer()) : kInvalidId;
                desc.b = f.test() ? this->lowerExpr(*f.test()) : kInvalidId;
                desc.c = f.next() ? this->lowerExpr(*f.next()) : kInvalidId;
                desc.d = this->lowerStmt(*f.statement());
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const auto& stmt = s.as<SkSL::IfStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::If);
                desc.a = this->lowerExpr(*stmt.test());
                desc.b = this->lowerStmt(*stmt.ifTrue());
                desc.c = stmt.ifFalse() ? this->lowerStmt(*stmt.ifFalse()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kReturn: {
                const auto& r = s.as<SkSL::ReturnStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Return);
                desc.a = r.expression() ? this->lowerExpr(*r.expression()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Switch);
                desc.a = this->lowerExpr(*sw.value());
                cases.reserve(sw.cases().size());
                for (const auto& stmt : sw.cases()) {
                    const auto& c = stmt->as<SkSL::SwitchCase>();
                    SkiaRsSwitchCaseDesc cd{};
                    cd.is_default = c.isDefault();
                    cd.value = c.isDefault() ? 0 : c.value();
                    cd.stmt = this->lowerStmt(*c.statement());
                    cases.push_back(cd);
                }
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const auto& vd = s.as<SkSL::VarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::VarDeclaration);
                desc.opaque_decl_ptr = reinterpret_cast<size_t>(&vd);
                desc.a = this->lowerVar(vd.var());
                desc.b = this->lowerType(&vd.baseType());
                desc.array_size = vd.arraySize();
                desc.c = vd.value() ? this->lowerExpr(*vd.value()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kDiscard:
                SkDEBUGFAIL("Unsupported control flow");
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Discard);
                break;
            case SkSL::Statement::Kind::kNop:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Nop);
                break;
            default:
                SkDEBUGFAILF("unsupported statement: %s", s.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Nop);
                break;
        }

        return skia_rs_sksl_glsl_add_stmt(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          cases.data(),
                                          cases.size());
    }

    void lowerElement(const SkSL::ProgramElement& e, bool isShared) {
        SkiaRsElementDesc desc{};
        std::vector<uint32_t> bodyChildren;

        switch (e.kind()) {
            case SkSL::ProgramElement::Kind::kGlobalVar: {
                const auto& gv = e.as<SkSL::GlobalVarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::GlobalVar);
                desc.a = this->lowerStmt(gv.varDeclaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kFunction: {
                const auto& fn = e.as<SkSL::FunctionDefinition>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::Function);
                desc.a = this->lowerFuncDecl(&fn.declaration());
                const auto& block = fn.body()->as<SkSL::Block>();
                bodyChildren.reserve(block.children().size());
                for (const auto& stmt : block.children()) {
                    bodyChildren.push_back(this->lowerStmt(*stmt));
                }
                break;
            }
            case SkSL::ProgramElement::Kind::kFunctionPrototype:
                desc.kind = static_cast<uint8_t>(FfiElementKind::FunctionPrototype);
                desc.a = kInvalidId;
                break;
            case SkSL::ProgramElement::Kind::kStructDefinition: {
                const auto& sd = e.as<SkSL::StructDefinition>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::StructDefinition);
                desc.a = this->lowerType(&sd.type());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported program element %s\n", e.description().c_str());
                return;
        }

        skia_rs_sksl_glsl_add_element(
                fRustProg, &desc, bodyChildren.data(), bodyChildren.size(), isShared);
    }

    const SkSL::Program& fProgram;
    void* fRustProg;
    uint32_t fNextCallSiteId = 0;

    skia_private::THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    skia_private::THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    skia_private::THashMap<const SkSL::FunctionDeclaration*, uint32_t> fFuncMap;
    skia_private::THashMap<const SkSL::FunctionCall*, uint32_t> fCallSiteMap;
};

void cb_get_main_name(void* ctx, void* ret_ctx, FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string res = cb->getMainName();
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_get_mangled_name(void* ctx,
                         const uint8_t* name_ptr,
                         size_t name_len,
                         void* ret_ctx,
                         FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string name(reinterpret_cast<const char*>(name_ptr), name_len);
    std::string res = cb->getMangledName(name.c_str());
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_define_function(void* ctx,
                        const uint8_t* decl_ptr,
                        size_t decl_len,
                        const uint8_t* body_ptr,
                        size_t body_len,
                        bool is_main) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string decl(reinterpret_cast<const char*>(decl_ptr), decl_len);
    std::string body(reinterpret_cast<const char*>(body_ptr), body_len);
    cb->defineFunction(decl.c_str(), body.c_str(), is_main);
}

void cb_declare_function(void* ctx, const uint8_t* decl_ptr, size_t decl_len) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string decl(reinterpret_cast<const char*>(decl_ptr), decl_len);
    cb->declareFunction(decl.c_str());
}

void cb_define_struct(void* ctx, const uint8_t* def_ptr, size_t def_len) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string def(reinterpret_cast<const char*>(def_ptr), def_len);
    cb->defineStruct(def.c_str());
}

void cb_declare_global(void* ctx, const uint8_t* decl_ptr, size_t decl_len) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string decl(reinterpret_cast<const char*>(decl_ptr), decl_len);
    cb->declareGlobal(decl.c_str());
}

void cb_declare_uniform(void* ctx,
                        size_t opaque_decl_ptr,
                        void* ret_ctx,
                        FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    const auto* decl = reinterpret_cast<const SkSL::VarDeclaration*>(opaque_decl_ptr);
    std::string res = cb->declareUniform(decl);
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_sample_shader(void* ctx,
                      int32_t index,
                      const uint8_t* coords_ptr,
                      size_t coords_len,
                      void* ret_ctx,
                      FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string coords(reinterpret_cast<const char*>(coords_ptr), coords_len);
    std::string res = cb->sampleShader(index, std::move(coords));
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_sample_color_filter(void* ctx,
                            int32_t index,
                            const uint8_t* color_ptr,
                            size_t color_len,
                            void* ret_ctx,
                            FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string color(reinterpret_cast<const char*>(color_ptr), color_len);
    std::string res = cb->sampleColorFilter(index, std::move(color));
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_sample_blender(void* ctx,
                       int32_t index,
                       const uint8_t* src_ptr,
                       size_t src_len,
                       const uint8_t* dst_ptr,
                       size_t dst_len,
                       void* ret_ctx,
                       FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string src(reinterpret_cast<const char*>(src_ptr), src_len);
    std::string dst(reinterpret_cast<const char*>(dst_ptr), dst_len);
    std::string res = cb->sampleBlender(index, std::move(src), std::move(dst));
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_to_linear_srgb(void* ctx,
                       const uint8_t* color_ptr,
                       size_t color_len,
                       void* ret_ctx,
                       FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string color(reinterpret_cast<const char*>(color_ptr), color_len);
    std::string res = cb->toLinearSrgb(std::move(color));
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

void cb_from_linear_srgb(void* ctx,
                         const uint8_t* color_ptr,
                         size_t color_len,
                         void* ret_ctx,
                         FfiReturnStringReceiver on_ret) {
    auto* cb = static_cast<SkSL::PipelineStage::Callbacks*>(ctx);
    std::string color(reinterpret_cast<const char*>(color_ptr), color_len);
    std::string res = cb->fromLinearSrgb(std::move(color));
    on_ret(ret_ctx, reinterpret_cast<const uint8_t*>(res.data()), res.size());
}

}  // namespace

namespace SkSL {
namespace PipelineStage {

void ConvertProgram(const Program& program,
                    const char* sampleCoords,
                    const char* inputColor,
                    const char* destColor,
                    Callbacks* callbacks) {
    Analysis::SpecializationInfo specInfo;
    Analysis::FindFunctionsToSpecialize(program, &specInfo, [](const Variable& param) {
        return param.type().isEffectChild();
    });

    void* rustProg = skia_rs_sksl_glsl_program_new();
    StageProgramLowerer lowerer(program, rustProg);
    lowerer.lowerAll(specInfo);

    SkiaRsPipelineStageConfig cfg{};
    pack_cstr(sampleCoords, cfg.sample_coords_ptr, cfg.sample_coords_len);
    pack_cstr(inputColor, cfg.input_color_ptr, cfg.input_color_len);
    pack_cstr(destColor, cfg.dest_color_ptr, cfg.dest_color_len);
    cfg.program_kind = static_cast<int8_t>(program.fConfig->fKind);

    SkiaRsPipelineStageCallbacks cbs{};
    cbs.ctx = callbacks;
    cbs.get_main_name = cb_get_main_name;
    cbs.get_mangled_name = cb_get_mangled_name;
    cbs.define_function = cb_define_function;
    cbs.declare_function = cb_declare_function;
    cbs.define_struct = cb_define_struct;
    cbs.declare_global = cb_declare_global;
    cbs.declare_uniform = cb_declare_uniform;
    cbs.sample_shader = cb_sample_shader;
    cbs.sample_color_filter = cb_sample_color_filter;
    cbs.sample_blender = cb_sample_blender;
    cbs.to_linear_srgb = cb_to_linear_srgb;
    cbs.from_linear_srgb = cb_from_linear_srgb;

    skia_rs_sksl_stage_convert(rustProg, &cfg, &cbs);
    skia_rs_sksl_glsl_program_free(rustProg);
}

}  // namespace PipelineStage
}  // namespace SkSL
