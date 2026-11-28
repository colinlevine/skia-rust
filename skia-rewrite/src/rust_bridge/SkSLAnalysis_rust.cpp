/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.5 C++/Rust FFI bridge (Part 1 of 2):
// Replaces 8 C++ files:
//   src/sksl/SkSLAnalysis.cpp
//   src/sksl/analysis/SkSLHasSideEffects.cpp
//   src/sksl/analysis/SkSLIsConstantExpression.cpp
//   src/sksl/analysis/SkSLIsDynamicallyUniformExpression.cpp
//   src/sksl/analysis/SkSLIsSameExpressionTree.cpp
//   src/sksl/analysis/SkSLIsTrivialExpression.cpp
//   src/sksl/analysis/SkSLReturnsInputAlpha.cpp
//   src/sksl/analysis/SkSLSymbolTableStackBuilder.cpp
//
// Companion bridge file:
//   src/rust_bridge/SkSLAnalysisPasses_rust.cpp (replaces the other 10 analysis/*.cpp files)

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkSLSampleUsage.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/analysis/SkSLNoOpErrorReporter.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/analysis/SkSLProgramVisitor.h"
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
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/transform/SkSLProgramWriter.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace {

// ============================================================================
// Shared #[repr(C)] FFI structs (verified by compile-time static_asserts)
// ============================================================================

struct SkiaRsTypeKey {
    uintptr_t resolved_id;
    int32_t array_columns;
    bool is_array;
    uint8_t pad[3];
};

struct SkiaRsExprNode {
    double literal_value;
    SkiaRsTypeKey type_key;
    uintptr_t var_id;
    int32_t kind;
    int32_t modifier_flags;
    uint32_t type_slot_count;
    int32_t field_index;
    uint32_t first_child;
    uint32_t child_count;
    uint32_t pos_index;
    uint8_t op;
    int8_t var_ref_kind;
    int8_t var_storage;
    bool is_int_literal;
    bool type_is_float_comp;
    uint8_t swizzle_len;
    int8_t swizzle_comps[4];
    uint8_t pad[2];
};

struct SkiaRsEs2IndexEvent {
    uintptr_t var_id;
    int32_t kind;
    uint32_t expr_root;
    uint32_t pos_index;
    uint32_t pad;
};

struct SkiaRsVarRefEntry {
    uintptr_t var_id;
    int8_t ref_kind;
    uint8_t pad[7];
};

struct SkiaRsReturnOpaqueSite {
    double const_val3;
    uint32_t slot_count;
    bool has_expr;
    bool has_const_val3;
    uint8_t pad[2];
};

struct SkiaRsAssignableError {
    int32_t kind;
    uint32_t node_idx;
    uint32_t field_access_node_idx;
};

struct SkiaRsSampleUsageEvent {
    int32_t kind;
    bool first_arg_is_float2;
    bool first_arg_is_main_coords;
    uint8_t pad[2];
};

struct SkiaRsSampleUsageResult {
    int32_t kind;
    int32_t elided_sample_coord_count;
};

struct SkiaRsBuiltinVarEntry {
    int32_t builtin;
    int32_t read_count;
};

struct SkiaRsIntrinsicCallCount {
    int32_t count;
    int8_t intrinsic_kind;
    uint8_t pad[3];
};

using SkiaRsAssignableErrorCb =
    void (*)(void* ctx, const SkiaRsAssignableError* errors, size_t count);
using SkiaRsStringCb = void (*)(void* ctx, const uint8_t* ptr, size_t len);

// ============================================================================
// Mandatory compile-time static_asserts verifying ALL shared enums & ABI layouts
// ============================================================================

// ProgramElementKind
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kExtension) == 0);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunction) == 1);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunctionPrototype) == 2);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kGlobalVar) == 3);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kInterfaceBlock) == 4);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kModifiers) == 5);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kStructDefinition) == 6);

// StatementKind
static_assert(static_cast<int32_t>(SkSL::StatementKind::kBlock) == 12);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kBreak) == 13);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kContinue) == 14);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kDiscard) == 15);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kDo) == 16);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kExpression) == 17);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kFor) == 18);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kIf) == 19);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kNop) == 20);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kReturn) == 21);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kSwitch) == 22);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kSwitchCase) == 23);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kVarDeclaration) == 24);

// ExpressionKind
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kBinary) == 25);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kChildCall) == 26);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorArray) == 27);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorArrayCast) == 28);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorCompound) == 29);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorCompoundCast) == 30);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorDiagonalMatrix) == 31);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorMatrixResize) == 32);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorScalarCast) == 33);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorSplat) == 34);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorStruct) == 35);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kEmpty) == 36);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFieldAccess) == 37);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFunctionReference) == 38);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFunctionCall) == 39);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kIndex) == 40);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kLiteral) == 41);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kMethodReference) == 42);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPoison) == 43);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPostfix) == 44);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPrefix) == 45);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kSetting) == 46);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kSwizzle) == 47);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kTernary) == 48);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kTypeReference) == 49);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kVariableReference) == 50);

// OperatorKind
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUS) == 0);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUS) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALNOT) == 7);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISENOT) == 11);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQ) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQEQ) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::NEQ) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LT) == 18);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GT) == 19);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LTEQ) == 20);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GTEQ) == 21);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSEQ) == 22);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSEQ) == 23);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEXOREQ) == 31);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSPLUS) == 32);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSMINUS) == 33);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::COMMA) == 34);

// ProgramKind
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

// VariableRefKind & VariableStorage
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kRead) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kWrite) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kReadWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kPointer) == 3);

static_assert(static_cast<int8_t>(SkSL::VariableStorage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kParameter) == 3);

// ReturnComplexity & SampleUsage::Kind
static_assert(static_cast<int32_t>(SkSL::Analysis::ReturnComplexity::kSingleSafeReturn) == 0);
static_assert(static_cast<int32_t>(SkSL::Analysis::ReturnComplexity::kScopedReturns) == 1);
static_assert(static_cast<int32_t>(SkSL::Analysis::ReturnComplexity::kEarlyReturns) == 2);

static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kPassThrough) == 1);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kUniformMatrix) == 2);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kFragCoord) == 3);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kExplicit) == 4);

// ModifierFlag & LayoutFlag
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kPure) == (1 << 16));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBinding) == (1 << 6));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kSet) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeX) == (1 << 20));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeY) == (1 << 21));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeZ) == (1 << 22));

// IntrinsicKind & constants
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_fromLinearSrgb_IntrinsicKind) == 39);
static_assert(static_cast<int8_t>(SkSL::k_toLinearSrgb_IntrinsicKind) == 106);
static_assert(SK_FRAGCOORD_BUILTIN == 15);
static_assert(SkSL::kVariableSlotLimit == 100000);

// Struct ABI layout static_asserts
static_assert(sizeof(SkiaRsTypeKey) == sizeof(uintptr_t) + 8);
static_assert(offsetof(SkiaRsTypeKey, resolved_id) == 0);
static_assert(offsetof(SkiaRsTypeKey, array_columns) == sizeof(uintptr_t));
static_assert(offsetof(SkiaRsTypeKey, is_array) == sizeof(uintptr_t) + 4);

static_assert(offsetof(SkiaRsExprNode, literal_value) == 0);
static_assert(offsetof(SkiaRsExprNode, type_key) == 8);
static_assert(offsetof(SkiaRsExprNode, var_id) == 8 + sizeof(SkiaRsTypeKey));

static_assert(sizeof(SkiaRsAssignableError) == 12);
static_assert(offsetof(SkiaRsAssignableError, kind) == 0);
static_assert(offsetof(SkiaRsAssignableError, node_idx) == 4);
static_assert(offsetof(SkiaRsAssignableError, field_access_node_idx) == 8);

static_assert(sizeof(SkiaRsSampleUsageEvent) == 8);
static_assert(offsetof(SkiaRsSampleUsageEvent, kind) == 0);
static_assert(offsetof(SkiaRsSampleUsageEvent, first_arg_is_float2) == 4);
static_assert(offsetof(SkiaRsSampleUsageEvent, first_arg_is_main_coords) == 5);

static_assert(sizeof(SkiaRsSampleUsageResult) == 8);
static_assert(offsetof(SkiaRsSampleUsageResult, kind) == 0);
static_assert(offsetof(SkiaRsSampleUsageResult, elided_sample_coord_count) == 4);

static_assert(sizeof(SkiaRsBuiltinVarEntry) == 8);
static_assert(sizeof(SkiaRsIntrinsicCallCount) == 8);
static_assert(sizeof(SkiaRsReturnOpaqueSite) == 16);
static_assert(offsetof(SkiaRsReturnOpaqueSite, const_val3) == 0);
static_assert(offsetof(SkiaRsReturnOpaqueSite, slot_count) == 8);
static_assert(offsetof(SkiaRsReturnOpaqueSite, has_expr) == 12);
static_assert(offsetof(SkiaRsReturnOpaqueSite, has_const_val3) == 13);

extern "C" {

int32_t skia_rs_sksl_analysis_symbol_table_stack_action(int32_t stmt_kind);

bool skia_rs_sksl_analysis_has_side_effects(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

bool skia_rs_sksl_analysis_is_compile_time_constant(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

bool skia_rs_sksl_analysis_is_constant_expression(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

bool skia_rs_sksl_analysis_validate_indexing_for_es2(
    const SkiaRsEs2IndexEvent* events, size_t event_count,
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count,
    uint32_t* out_pos_index, const uint8_t** out_msg_ptr, size_t* out_msg_len);

bool skia_rs_sksl_analysis_is_dynamically_uniform_expression(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

bool skia_rs_sksl_analysis_is_same_expression_tree(
    const SkiaRsExprNode* left_nodes, size_t left_node_count,
    const uint32_t* left_children, size_t left_child_count, uint32_t left_root,
    const SkiaRsExprNode* right_nodes, size_t right_node_count,
    const uint32_t* right_children, size_t right_child_count, uint32_t right_root);

bool skia_rs_sksl_analysis_is_trivial_expression(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

uintptr_t skia_rs_sksl_analysis_get_root_variable(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root);

bool skia_rs_sksl_analysis_contains_variable(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root,
    uintptr_t target_var_id);

bool skia_rs_sksl_analysis_is_rtadjust_name(const uint8_t* ptr, size_t len);

bool skia_rs_sksl_analysis_statement_writes_to_variable(
    const SkiaRsVarRefEntry* refs, size_t ref_count, uintptr_t target_var_id);

bool skia_rs_sksl_analysis_returns_input_alpha(
    size_t param_count, int32_t param0_columns, bool param0_component_is_float,
    int32_t param0_write_count, uintptr_t input_var_id,
    const uint32_t* return_roots, size_t return_root_count,
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count);

bool skia_rs_sksl_analysis_returns_opaque_color(
    const SkiaRsReturnOpaqueSite* sites, size_t site_count);

bool skia_rs_sksl_analysis_is_assignable(
    const SkiaRsExprNode* nodes, size_t node_count,
    const uint32_t* child_indices, size_t child_count, uint32_t root,
    uint32_t* out_assigned_var_node,
    SkiaRsAssignableErrorCb err_cb, void* ctx);

void skia_rs_sksl_analysis_format_assignable_error(
    int32_t kind, const uint8_t* name_ptr, size_t name_len,
    SkiaRsStringCb cb, void* ctx);

void skia_rs_sksl_analysis_format_update_var_ref_kind_error(
    const uint8_t* desc_ptr, size_t desc_len, SkiaRsStringCb cb, void* ctx);

bool skia_rs_sksl_analysis_detect_var_decl_without_scope(
    int32_t stmt_kind, bool block_is_scope, bool block_is_empty,
    bool first_child_is_var_decl);

void skia_rs_sksl_analysis_format_var_decl_without_scope_error(
    const uint8_t* name_ptr, size_t name_len, SkiaRsStringCb cb, void* ctx);

SkiaRsSampleUsageResult skia_rs_sksl_analysis_compute_sample_usage(
    const SkiaRsSampleUsageEvent* events, size_t event_count, bool writes_to_sample_coords);

bool skia_rs_sksl_analysis_references_builtin(
    const SkiaRsBuiltinVarEntry* entries, size_t count, int32_t target_builtin);

bool skia_rs_sksl_analysis_calls_color_transform_intrinsics(
    const SkiaRsIntrinsicCallCount* entries, size_t count);

int32_t skia_rs_sksl_analysis_clamp_node_count(int32_t visited, int32_t limit);

}  // extern "C"

// ============================================================================
// Arena serialization helpers
// ============================================================================

static SkiaRsTypeKey make_type_key(const SkSL::Type& type) {
    const SkSL::Type& resolved = type.resolve();
    if (resolved.isArray()) {
        return SkiaRsTypeKey{
            reinterpret_cast<uintptr_t>(&resolved.componentType().resolve()),
            static_cast<int32_t>(resolved.columns()),
            true,
            {0, 0, 0},
        };
    }
    return SkiaRsTypeKey{
        reinterpret_cast<uintptr_t>(&resolved),
        0,
        false,
        {0, 0, 0},
    };
}

struct ExprArena {
    std::vector<SkiaRsExprNode> nodes;
    std::vector<uint32_t> children;
    std::vector<const SkSL::Expression*> exprPtrs;

    uint32_t serialize(const SkSL::Expression& e, bool trackPtrs = false) {
        using EK = SkSL::ExpressionKind;
        SkiaRsExprNode node{};
        node.kind = static_cast<int32_t>(e.kind());
        node.type_key = make_type_key(e.type());
        size_t slots = e.type().slotCount();
        node.type_slot_count = slots > std::numeric_limits<uint32_t>::max()
                                   ? std::numeric_limits<uint32_t>::max()
                                   : static_cast<uint32_t>(slots);
        node.type_is_float_comp = e.type().componentType().isFloat();

        std::vector<uint32_t> childList;
        switch (e.kind()) {
            case EK::kEmpty:
            case EK::kFunctionReference:
            case EK::kMethodReference:
            case EK::kPoison:
            case EK::kSetting:
            case EK::kTypeReference:
                break;

            case EK::kLiteral:
                node.literal_value = e.as<SkSL::Literal>().value();
                node.is_int_literal = e.isIntLiteral();
                break;

            case EK::kVariableReference: {
                const auto& vr = e.as<SkSL::VariableReference>();
                const SkSL::Variable* v = vr.variable();
                node.var_id = reinterpret_cast<uintptr_t>(v);
                node.var_ref_kind = static_cast<int8_t>(vr.refKind());
                if (v) {
                    node.var_storage = static_cast<int8_t>(v->storage());
                    node.modifier_flags = static_cast<int32_t>(v->modifierFlags().value());
                }
                break;
            }
            case EK::kBinary: {
                const auto& b = e.as<SkSL::BinaryExpression>();
                node.op = static_cast<uint8_t>(b.getOperator().kind());
                if (b.left()) {
                    childList.push_back(this->serialize(*b.left(), trackPtrs));
                }
                if (b.right()) {
                    childList.push_back(this->serialize(*b.right(), trackPtrs));
                }
                break;
            }
            case EK::kChildCall: {
                const auto& cc = e.as<SkSL::ChildCall>();
                node.var_id = reinterpret_cast<uintptr_t>(&cc.child());
                for (const auto& arg : cc.arguments()) {
                    if (arg) {
                        childList.push_back(this->serialize(*arg, trackPtrs));
                    }
                }
                break;
            }
            case EK::kConstructorArray:
            case EK::kConstructorArrayCast:
            case EK::kConstructorCompound:
            case EK::kConstructorCompoundCast:
            case EK::kConstructorDiagonalMatrix:
            case EK::kConstructorMatrixResize:
            case EK::kConstructorScalarCast:
            case EK::kConstructorSplat:
            case EK::kConstructorStruct: {
                const auto& ctor = e.asAnyConstructor();
                for (const auto& arg : ctor.argumentSpan()) {
                    if (arg) {
                        childList.push_back(this->serialize(*arg, trackPtrs));
                    }
                }
                break;
            }
            case EK::kFieldAccess: {
                const auto& f = e.as<SkSL::FieldAccess>();
                node.field_index = f.fieldIndex();
                if (f.base()) {
                    childList.push_back(this->serialize(*f.base(), trackPtrs));
                }
                break;
            }
            case EK::kFunctionCall: {
                const auto& c = e.as<SkSL::FunctionCall>();
                node.modifier_flags = static_cast<int32_t>(c.function().modifierFlags().value());
                for (const auto& arg : c.arguments()) {
                    if (arg) {
                        childList.push_back(this->serialize(*arg, trackPtrs));
                    }
                }
                break;
            }
            case EK::kIndex: {
                const auto& i = e.as<SkSL::IndexExpression>();
                childList.push_back(this->serialize(*i.base(), trackPtrs));
                childList.push_back(this->serialize(*i.index(), trackPtrs));
                break;
            }
            case EK::kPostfix: {
                const auto& p = e.as<SkSL::PostfixExpression>();
                node.op = static_cast<uint8_t>(p.getOperator().kind());
                childList.push_back(this->serialize(*p.operand(), trackPtrs));
                break;
            }
            case EK::kPrefix: {
                const auto& p = e.as<SkSL::PrefixExpression>();
                node.op = static_cast<uint8_t>(p.getOperator().kind());
                childList.push_back(this->serialize(*p.operand(), trackPtrs));
                break;
            }
            case EK::kSwizzle: {
                const auto& s = e.as<SkSL::Swizzle>();
                const auto& comps = s.components();
                node.swizzle_len = static_cast<uint8_t>(std::min<size_t>(comps.size(), 4));
                for (uint8_t k = 0; k < node.swizzle_len; ++k) {
                    node.swizzle_comps[k] = comps[k];
                }
                if (s.base()) {
                    childList.push_back(this->serialize(*s.base(), trackPtrs));
                }
                break;
            }
            case EK::kTernary: {
                const auto& t = e.as<SkSL::TernaryExpression>();
                childList.push_back(this->serialize(*t.test(), trackPtrs));
                if (t.ifTrue()) {
                    childList.push_back(this->serialize(*t.ifTrue(), trackPtrs));
                }
                if (t.ifFalse()) {
                    childList.push_back(this->serialize(*t.ifFalse(), trackPtrs));
                }
                break;
            }
            default:
                SkUNREACHABLE;
        }

        node.first_child = static_cast<uint32_t>(children.size());
        node.child_count = static_cast<uint32_t>(childList.size());
        children.insert(children.end(), childList.begin(), childList.end());

        uint32_t idx = static_cast<uint32_t>(nodes.size());
        nodes.push_back(node);
        if (trackPtrs) {
            exprPtrs.push_back(&e);
        }
        return idx;
    }
};

static void copy_string_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<std::string*>(ctx);
    out->assign(reinterpret_cast<const char*>(ptr), len);
}

}  // namespace

namespace SkSL {

// ============================================================================
// Analysis::GetSampleUsage
// ============================================================================

SampleUsage Analysis::GetSampleUsage(const Program& program,
                                     const Variable& child,
                                     bool writesToSampleCoords,
                                     int* elidedSampleCoordCount) {
    class Collector : public ProgramVisitor {
    public:
        Collector(const Context& context, const Variable& child)
                : fContext(context), fChild(child) {}

        bool visitProgramElement(const ProgramElement& pe) override {
            fMainCoordsParam = pe.is<FunctionDefinition>()
                                   ? pe.as<FunctionDefinition>().declaration().getMainCoordsParameter()
                                   : nullptr;
            return INHERITED::visitProgramElement(pe);
        }

        bool visitExpression(const Expression& e) override {
            switch (e.kind()) {
                case ExpressionKind::kChildCall: {
                    const ChildCall& cc = e.as<ChildCall>();
                    if (&cc.child() == &fChild) {
                        const ExpressionArray& arguments = cc.arguments();
                        SkASSERT(!arguments.empty());
                        const Expression* maybeCoords = arguments[0].get();
                        bool isFloat2 = maybeCoords->type().matches(*fContext.fTypes.fFloat2);
                        bool isMainCoords =
                            isFloat2 && maybeCoords->is<VariableReference>() &&
                            maybeCoords->as<VariableReference>().variable() == fMainCoordsParam;
                        fEvents.push_back(SkiaRsSampleUsageEvent{
                            /*kind=*/0,
                            isFloat2,
                            isMainCoords,
                            {0, 0},
                        });
                    }
                    break;
                }
                case ExpressionKind::kFunctionCall: {
                    const FunctionCall& call = e.as<FunctionCall>();
                    for (const std::unique_ptr<Expression>& arg : call.arguments()) {
                        if (arg->is<VariableReference>() &&
                            arg->as<VariableReference>().variable() == &fChild) {
                            fEvents.push_back(SkiaRsSampleUsageEvent{
                                /*kind=*/1,
                                false,
                                false,
                                {0, 0},
                            });
                            break;
                        }
                    }
                    break;
                }
                default:
                    break;
            }
            return INHERITED::visitExpression(e);
        }

        std::vector<SkiaRsSampleUsageEvent> fEvents;

    private:
        const Context& fContext;
        const Variable& fChild;
        const Variable* fMainCoordsParam = nullptr;
        using INHERITED = ProgramVisitor;
    };

    Collector collector(*program.fContext, child);
    collector.visit(program);

    SkiaRsSampleUsageResult res = skia_rs_sksl_analysis_compute_sample_usage(
        collector.fEvents.data(), collector.fEvents.size(), writesToSampleCoords);
    if (elidedSampleCoordCount) {
        *elidedSampleCoordCount += res.elided_sample_coord_count;
    }
    return SampleUsage(static_cast<SampleUsage::Kind>(res.kind), /*hasPerspective=*/false);
}

// ============================================================================
// Program-level queries
// ============================================================================

bool Analysis::ReferencesBuiltin(const Program& program, int builtin) {
    SkASSERT(program.fUsage);
    std::vector<SkiaRsBuiltinVarEntry> entries;
    entries.reserve(program.fUsage->fVariableCounts.count());
    for (const auto& [variable, counts] : program.fUsage->fVariableCounts) {
        entries.push_back(SkiaRsBuiltinVarEntry{
            static_cast<int32_t>(variable->layout().fBuiltin),
            static_cast<int32_t>(counts.fRead),
        });
    }
    return skia_rs_sksl_analysis_references_builtin(
        entries.data(), entries.size(), static_cast<int32_t>(builtin));
}

bool Analysis::ReferencesSampleCoords(const Program& program) {
    for (const std::unique_ptr<ProgramElement>& pe : program.fOwnedElements) {
        if (pe->is<FunctionDefinition>()) {
            const FunctionDeclaration& func = pe->as<FunctionDefinition>().declaration();
            if (func.isMain()) {
                if (const Variable* coords = func.getMainCoordsParameter()) {
                    ProgramUsage::VariableCounts counts = program.fUsage->get(*coords);
                    return counts.fRead > 0;
                }
            }
        }
    }
    return false;
}

bool Analysis::ReferencesFragCoords(const Program& program) {
    return Analysis::ReferencesBuiltin(program, SK_FRAGCOORD_BUILTIN);
}

bool Analysis::CallsSampleOutsideMain(const Program& program) {
    class SampleOutsideMainVisitor : public ProgramVisitor {
    public:
        bool visitExpression(const Expression& e) override {
            if (e.is<ChildCall>()) {
                return true;
            }
            return INHERITED::visitExpression(e);
        }

        bool visitProgramElement(const ProgramElement& p) override {
            return p.is<FunctionDefinition>() &&
                   !p.as<FunctionDefinition>().declaration().isMain() &&
                   INHERITED::visitProgramElement(p);
        }

        using INHERITED = ProgramVisitor;
    };

    SampleOutsideMainVisitor visitor;
    return visitor.visit(program);
}

bool Analysis::CallsColorTransformIntrinsics(const Program& program) {
    std::vector<SkiaRsIntrinsicCallCount> entries;
    entries.reserve(program.usage()->fCallCounts.count());
    for (const auto& [symbol, count] : program.usage()->fCallCounts) {
        const FunctionDeclaration& fn = symbol->as<FunctionDeclaration>();
        entries.push_back(SkiaRsIntrinsicCallCount{
            static_cast<int32_t>(count),
            static_cast<int8_t>(fn.intrinsicKind()),
            {0, 0, 0},
        });
    }
    return skia_rs_sksl_analysis_calls_color_transform_intrinsics(entries.data(), entries.size());
}

bool Analysis::ReturnsOpaqueColor(const FunctionDefinition& function) {
    class ReturnCollector : public ProgramVisitor {
    public:
        bool visitStatement(const Statement& s) override {
            if (s.is<ReturnStatement>()) {
                const Expression* e = s.as<ReturnStatement>().expression().get();
                SkiaRsReturnOpaqueSite site{};
                if (e) {
                    site.has_expr = true;
                    size_t slots = e->type().slotCount();
                    site.slot_count = slots > std::numeric_limits<uint32_t>::max()
                                          ? std::numeric_limits<uint32_t>::max()
                                          : static_cast<uint32_t>(slots);
                    if (site.slot_count == 4) {
                        std::optional<double> val3 =
                            ConstantFolder::GetConstantValueForVariable(*e)->getConstantValue(3);
                        if (val3.has_value()) {
                            site.has_const_val3 = true;
                            site.const_val3 = *val3;
                        }
                    }
                }
                fSites.push_back(site);
                return false;
            }
            return INHERITED::visitStatement(s);
        }

        bool visitExpression(const Expression&) override { return false; }

        using INHERITED = ProgramVisitor;
        using INHERITED::visitProgramElement;
        std::vector<SkiaRsReturnOpaqueSite> fSites;
    };

    ReturnCollector collector;
    collector.visitProgramElement(function);
    return skia_rs_sksl_analysis_returns_opaque_color(
        collector.fSites.data(), collector.fSites.size());
}

bool Analysis::ReturnsInputAlpha(const FunctionDefinition& function, const ProgramUsage& usage) {
    const FunctionDeclaration& decl = function.declaration();
    SkSpan<Variable* const> parameters = decl.parameters();
    if (parameters.size() != 1) {
        return skia_rs_sksl_analysis_returns_input_alpha(
            parameters.size(), 0, false, 0, 0, nullptr, 0, nullptr, 0, nullptr, 0);
    }
    const Variable* inputVar = parameters[0];
    int32_t writeCount = usage.get(*inputVar).fWrite;

    class ReturnExprCollector : public ProgramVisitor {
    public:
        bool visitStatement(const Statement& s) override {
            if (s.is<ReturnStatement>()) {
                const Expression* e = s.as<ReturnStatement>().expression().get();
                SkASSERT(e);
                fRoots.push_back(fArena.serialize(*e));
                return false;
            }
            return INHERITED::visitStatement(s);
        }

        bool visitExpression(const Expression&) override { return false; }

        using INHERITED = ProgramVisitor;
        using INHERITED::visitProgramElement;
        ExprArena fArena;
        std::vector<uint32_t> fRoots;
    };

    ReturnExprCollector collector;
    collector.visitProgramElement(function);

    return skia_rs_sksl_analysis_returns_input_alpha(
        parameters.size(),
        static_cast<int32_t>(inputVar->type().columns()),
        inputVar->type().componentType().isFloat(),
        writeCount,
        reinterpret_cast<uintptr_t>(inputVar),
        collector.fRoots.data(),
        collector.fRoots.size(),
        collector.fArena.nodes.data(),
        collector.fArena.nodes.size(),
        collector.fArena.children.data(),
        collector.fArena.children.size());
}

// ============================================================================
// Expression predicates
// ============================================================================

bool Analysis::ContainsRTAdjust(const Expression& expr) {
    class ContainsRTAdjustVisitor : public ProgramVisitor {
    public:
        bool visitExpression(const Expression& e) override {
            if (e.is<VariableReference>()) {
                std::string_view name = e.as<VariableReference>().variable()->name();
                if (skia_rs_sksl_analysis_is_rtadjust_name(
                        reinterpret_cast<const uint8_t*>(name.data()), name.size())) {
                    return true;
                }
            }
            return INHERITED::visitExpression(e);
        }

        using INHERITED = ProgramVisitor;
    };

    ContainsRTAdjustVisitor visitor;
    return visitor.visitExpression(expr);
}

bool Analysis::ContainsVariable(const Expression& expr, const Variable& var) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_contains_variable(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(),
        root, reinterpret_cast<uintptr_t>(&var));
}

const Variable* Analysis::GetRootVariable(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    uintptr_t varId = skia_rs_sksl_analysis_get_root_variable(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
    return reinterpret_cast<const Variable*>(varId);
}

bool Analysis::HasSideEffects(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_has_side_effects(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
}

bool Analysis::IsCompileTimeConstant(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_is_compile_time_constant(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
}

bool Analysis::IsConstantExpression(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_is_constant_expression(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
}

void Analysis::ValidateIndexingForES2(const ProgramElement& pe, ErrorReporter& errors) {
    class ES2EventCollector : public ProgramVisitor {
    public:
        bool visitStatement(const Statement& s) override {
            if (s.is<ForStatement>()) {
                const ForStatement& f = s.as<ForStatement>();
                SkASSERT(f.initializer() && f.initializer()->is<VarDeclaration>());
                const Variable* var = f.initializer()->as<VarDeclaration>().var();
                uintptr_t varId = reinterpret_cast<uintptr_t>(var);
                fEvents.push_back(SkiaRsEs2IndexEvent{varId, /*PushLoopVar=*/0, 0, 0, 0});
                bool result = this->visitStatement(*f.statement());
                fEvents.push_back(SkiaRsEs2IndexEvent{varId, /*PopLoopVar=*/1, 0, 0, 0});
                return result;
            }
            return INHERITED::visitStatement(s);
        }

        bool visitExpression(const Expression& e) override {
            if (e.is<IndexExpression>()) {
                const IndexExpression& i = e.as<IndexExpression>();
                uint32_t posIdx = static_cast<uint32_t>(fPositions.size());
                fPositions.push_back(i.fPosition);
                uint32_t root = fArena.serialize(*i.index());
                fEvents.push_back(SkiaRsEs2IndexEvent{0, /*CheckIndexExpr=*/2, root, posIdx, 0});
            }
            return INHERITED::visitExpression(e);
        }

        using ProgramVisitor::visitProgramElement;
        using INHERITED = ProgramVisitor;

        ExprArena fArena;
        std::vector<SkiaRsEs2IndexEvent> fEvents;
        std::vector<Position> fPositions;
    };

    ES2EventCollector collector;
    collector.visitProgramElement(pe);

    uint32_t errPosIdx = 0;
    const uint8_t* msgPtr = nullptr;
    size_t msgLen = 0;
    if (skia_rs_sksl_analysis_validate_indexing_for_es2(
            collector.fEvents.data(), collector.fEvents.size(),
            collector.fArena.nodes.data(), collector.fArena.nodes.size(),
            collector.fArena.children.data(), collector.fArena.children.size(),
            &errPosIdx, &msgPtr, &msgLen)) {
        errors.error(collector.fPositions[errPosIdx],
                     std::string_view(reinterpret_cast<const char*>(msgPtr), msgLen));
    }
}

bool Analysis::IsDynamicallyUniformExpression(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_is_dynamically_uniform_expression(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
}

bool Analysis::IsSameExpressionTree(const Expression& left, const Expression& right) {
    ExprArena leftArena;
    uint32_t leftRoot = leftArena.serialize(left);
    ExprArena rightArena;
    uint32_t rightRoot = rightArena.serialize(right);
    return skia_rs_sksl_analysis_is_same_expression_tree(
        leftArena.nodes.data(), leftArena.nodes.size(),
        leftArena.children.data(), leftArena.children.size(), leftRoot,
        rightArena.nodes.data(), rightArena.nodes.size(),
        rightArena.children.data(), rightArena.children.size(), rightRoot);
}

bool Analysis::IsTrivialExpression(const Expression& expr) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr);
    return skia_rs_sksl_analysis_is_trivial_expression(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(), root);
}

bool Analysis::DetectVarDeclarationWithoutScope(const Statement& stmt, ErrorReporter* errors) {
    bool blockIsScope = false;
    bool blockIsEmpty = true;
    bool firstChildIsVarDecl = false;
    const Variable* var = nullptr;

    if (stmt.is<VarDeclaration>()) {
        var = stmt.as<VarDeclaration>().var();
    } else if (stmt.is<Block>()) {
        const Block& block = stmt.as<Block>();
        blockIsScope = block.isScope();
        blockIsEmpty = block.children().empty();
        if (!blockIsEmpty && block.children().front()->is<VarDeclaration>()) {
            firstChildIsVarDecl = true;
            var = block.children().front()->as<VarDeclaration>().var();
        }
    }

    if (!skia_rs_sksl_analysis_detect_var_decl_without_scope(
            static_cast<int32_t>(stmt.kind()), blockIsScope, blockIsEmpty, firstChildIsVarDecl)) {
        return false;
    }

    SkASSERT(var);
    if (errors) {
        std::string msg;
        std::string_view name = var->name();
        skia_rs_sksl_analysis_format_var_decl_without_scope_error(
            reinterpret_cast<const uint8_t*>(name.data()), name.size(), copy_string_cb, &msg);
        errors->error(var->fPosition, std::move(msg));
    }
    return true;
}

int Analysis::NodeCountUpToLimit(const FunctionDefinition& function, int limit) {
    class NodeCountVisitor : public ProgramVisitor {
    public:
        NodeCountVisitor(int limit) : fLimit(limit) {}

        int visit(const Statement& s) {
            this->visitStatement(s);
            return skia_rs_sksl_analysis_clamp_node_count(fCount, fLimit);
        }

        bool visitExpression(const Expression& e) override {
            ++fCount;
            return (fCount >= fLimit) || INHERITED::visitExpression(e);
        }

        bool visitProgramElement(const ProgramElement& p) override {
            ++fCount;
            return (fCount >= fLimit) || INHERITED::visitProgramElement(p);
        }

        bool visitStatement(const Statement& s) override {
            ++fCount;
            return (fCount >= fLimit) || INHERITED::visitStatement(s);
        }

    private:
        int fCount = 0;
        int fLimit;
        using INHERITED = ProgramVisitor;
    };

    return NodeCountVisitor{limit}.visit(*function.body());
}

bool Analysis::StatementWritesToVariable(const Statement& stmt, const Variable& var) {
    class VarRefCollector : public ProgramVisitor {
    public:
        bool visit(const Statement& s) { return this->visitStatement(s); }

        bool visitExpression(const Expression& e) override {
            if (e.is<VariableReference>()) {
                const VariableReference& ref = e.as<VariableReference>();
                fRefs.push_back(SkiaRsVarRefEntry{
                    reinterpret_cast<uintptr_t>(ref.variable()),
                    static_cast<int8_t>(ref.refKind()),
                    {0, 0, 0, 0, 0, 0, 0},
                });
            }
            return INHERITED::visitExpression(e);
        }

        std::vector<SkiaRsVarRefEntry> fRefs;
        using INHERITED = ProgramVisitor;
    };

    VarRefCollector collector;
    collector.visit(stmt);
    return skia_rs_sksl_analysis_statement_writes_to_variable(
        collector.fRefs.data(), collector.fRefs.size(), reinterpret_cast<uintptr_t>(&var));
}

bool Analysis::IsAssignable(Expression& expr, AssignmentInfo* info, ErrorReporter* errors) {
    ExprArena arena;
    uint32_t root = arena.serialize(expr, /*trackPtrs=*/true);

    struct ErrCtx {
        ErrorReporter* errors;
        const std::vector<const Expression*>* exprPtrs;
    };
    ErrCtx errCtx{errors, &arena.exprPtrs};

    auto errCb = [](void* rawCtx, const SkiaRsAssignableError* errs, size_t count) {
        auto* ctx = static_cast<ErrCtx*>(rawCtx);
        if (!ctx->errors) {
            return;
        }
        for (size_t i = 0; i < count; ++i) {
            const SkiaRsAssignableError& e = errs[i];
            const Expression* nodeExpr = (*ctx->exprPtrs)[e.node_idx];
            std::string name;
            if (e.kind == 2 || e.kind == 3) {
                if (e.field_access_node_idx != std::numeric_limits<uint32_t>::max()) {
                    const Expression* fa = (*ctx->exprPtrs)[e.field_access_node_idx];
                    name = fa->as<FieldAccess>().description(OperatorPrecedence::kExpression);
                } else {
                    name = std::string(nodeExpr->as<VariableReference>().variable()->name());
                }
            }
            std::string msg;
            skia_rs_sksl_analysis_format_assignable_error(
                e.kind,
                reinterpret_cast<const uint8_t*>(name.data()),
                name.size(),
                copy_string_cb,
                &msg);
            ctx->errors->error(nodeExpr->fPosition, std::move(msg));
        }
    };

    uint32_t assignedNodeIdx = std::numeric_limits<uint32_t>::max();
    bool ok = skia_rs_sksl_analysis_is_assignable(
        arena.nodes.data(), arena.nodes.size(),
        arena.children.data(), arena.children.size(),
        root, &assignedNodeIdx, errCb, &errCtx);

    if (info) {
        if (assignedNodeIdx != std::numeric_limits<uint32_t>::max()) {
            const Expression* assignedExpr = arena.exprPtrs[assignedNodeIdx];
            info->fAssignedVar =
                const_cast<VariableReference*>(&assignedExpr->as<VariableReference>());
        } else {
            info->fAssignedVar = nullptr;
        }
    }
    return ok;
}

bool Analysis::UpdateVariableRefKind(Expression* expr,
                                     VariableReference::RefKind kind,
                                     ErrorReporter* errors) {
    Analysis::AssignmentInfo info;
    if (!Analysis::IsAssignable(*expr, &info, errors)) {
        return false;
    }
    if (!info.fAssignedVar) {
        if (errors) {
            std::string desc = expr->description();
            std::string msg;
            skia_rs_sksl_analysis_format_update_var_ref_kind_error(
                reinterpret_cast<const uint8_t*>(desc.data()), desc.size(), copy_string_cb, &msg);
            errors->error(expr->fPosition, std::move(msg));
        }
        return false;
    }
    info.fAssignedVar->setRefKind(kind);
    return true;
}

// ============================================================================
// Analysis::SymbolTableStackBuilder
// ============================================================================

Analysis::SymbolTableStackBuilder::SymbolTableStackBuilder(const Statement* stmt,
                                                           std::vector<SymbolTable*>* stack) {
    if (stmt) {
        int32_t action = skia_rs_sksl_analysis_symbol_table_stack_action(
            static_cast<int32_t>(stmt->kind()));
        if (action == 1) {
            if (SymbolTable* symbols = stmt->as<Block>().symbolTable()) {
                stack->push_back(symbols);
                fStackToPop = stack;
            }
        } else if (action == 2) {
            if (SymbolTable* symbols = stmt->as<ForStatement>().symbols()) {
                stack->push_back(symbols);
                fStackToPop = stack;
            }
        }
    }
}

Analysis::SymbolTableStackBuilder::~SymbolTableStackBuilder() {
    if (fStackToPop) {
        fStackToPop->pop_back();
    }
}

// ============================================================================
// ProgramVisitor / TProgramVisitor explicit instantiations
// ============================================================================

bool ProgramVisitor::visit(const Program& program) {
    for (const ProgramElement* pe : program.elements()) {
        if (this->visitProgramElement(*pe)) {
            return true;
        }
    }
    return false;
}

template <typename T> bool TProgramVisitor<T>::visitExpression(typename T::Expression& e) {
    switch (e.kind()) {
        case Expression::Kind::kEmpty:
        case Expression::Kind::kFunctionReference:
        case Expression::Kind::kLiteral:
        case Expression::Kind::kMethodReference:
        case Expression::Kind::kPoison:
        case Expression::Kind::kSetting:
        case Expression::Kind::kTypeReference:
        case Expression::Kind::kVariableReference:
            return false;

        case Expression::Kind::kBinary: {
            auto& b = e.template as<BinaryExpression>();
            return (b.left() && this->visitExpressionPtr(b.left())) ||
                   (b.right() && this->visitExpressionPtr(b.right()));
        }
        case Expression::Kind::kChildCall: {
            auto& c = e.template as<ChildCall>();
            for (auto& arg : c.arguments()) {
                if (arg && this->visitExpressionPtr(arg)) { return true; }
            }
            return false;
        }
        case Expression::Kind::kConstructorArray:
        case Expression::Kind::kConstructorArrayCast:
        case Expression::Kind::kConstructorCompound:
        case Expression::Kind::kConstructorCompoundCast:
        case Expression::Kind::kConstructorDiagonalMatrix:
        case Expression::Kind::kConstructorMatrixResize:
        case Expression::Kind::kConstructorScalarCast:
        case Expression::Kind::kConstructorSplat:
        case Expression::Kind::kConstructorStruct: {
            auto& c = e.asAnyConstructor();
            for (auto& arg : c.argumentSpan()) {
                if (this->visitExpressionPtr(arg)) { return true; }
            }
            return false;
        }
        case Expression::Kind::kFieldAccess:
            return this->visitExpressionPtr(e.template as<FieldAccess>().base());

        case Expression::Kind::kFunctionCall: {
            auto& c = e.template as<FunctionCall>();
            for (auto& arg : c.arguments()) {
                if (arg && this->visitExpressionPtr(arg)) { return true; }
            }
            return false;
        }
        case Expression::Kind::kIndex: {
            auto& i = e.template as<IndexExpression>();
            return this->visitExpressionPtr(i.base()) || this->visitExpressionPtr(i.index());
        }
        case Expression::Kind::kPostfix:
            return this->visitExpressionPtr(e.template as<PostfixExpression>().operand());

        case Expression::Kind::kPrefix:
            return this->visitExpressionPtr(e.template as<PrefixExpression>().operand());

        case Expression::Kind::kSwizzle: {
            auto& s = e.template as<Swizzle>();
            return s.base() && this->visitExpressionPtr(s.base());
        }

        case Expression::Kind::kTernary: {
            auto& t = e.template as<TernaryExpression>();
            return this->visitExpressionPtr(t.test()) ||
                   (t.ifTrue() && this->visitExpressionPtr(t.ifTrue())) ||
                   (t.ifFalse() && this->visitExpressionPtr(t.ifFalse()));
        }
        default:
            SkUNREACHABLE;
    }
}

template <typename T> bool TProgramVisitor<T>::visitStatement(typename T::Statement& s) {
    switch (s.kind()) {
        case Statement::Kind::kBreak:
        case Statement::Kind::kContinue:
        case Statement::Kind::kDiscard:
        case Statement::Kind::kNop:
            return false;

        case Statement::Kind::kBlock:
            for (auto& stmt : s.template as<Block>().children()) {
                if (stmt && this->visitStatementPtr(stmt)) {
                    return true;
                }
            }
            return false;

        case Statement::Kind::kSwitchCase: {
            auto& sc = s.template as<SwitchCase>();
            return this->visitStatementPtr(sc.statement());
        }
        case Statement::Kind::kDo: {
            auto& d = s.template as<DoStatement>();
            return this->visitExpressionPtr(d.test()) || this->visitStatementPtr(d.statement());
        }
        case Statement::Kind::kExpression:
            return this->visitExpressionPtr(s.template as<ExpressionStatement>().expression());

        case Statement::Kind::kFor: {
            auto& f = s.template as<ForStatement>();
            return (f.initializer() && this->visitStatementPtr(f.initializer())) ||
                   (f.test() && this->visitExpressionPtr(f.test())) ||
                   (f.next() && this->visitExpressionPtr(f.next())) ||
                   this->visitStatementPtr(f.statement());
        }
        case Statement::Kind::kIf: {
            auto& i = s.template as<IfStatement>();
            return (i.test() && this->visitExpressionPtr(i.test())) ||
                   (i.ifTrue() && this->visitStatementPtr(i.ifTrue())) ||
                   (i.ifFalse() && this->visitStatementPtr(i.ifFalse()));
        }
        case Statement::Kind::kReturn: {
            auto& r = s.template as<ReturnStatement>();
            return r.expression() && this->visitExpressionPtr(r.expression());
        }
        case Statement::Kind::kSwitch: {
            auto& sw = s.template as<SwitchStatement>();
            return this->visitExpressionPtr(sw.value()) || this->visitStatementPtr(sw.caseBlock());
        }
        case Statement::Kind::kVarDeclaration: {
            auto& v = s.template as<VarDeclaration>();
            return v.value() && this->visitExpressionPtr(v.value());
        }
        default:
            SkUNREACHABLE;
    }
}

template <typename T> bool TProgramVisitor<T>::visitProgramElement(typename T::ProgramElement& pe) {
    switch (pe.kind()) {
        case ProgramElement::Kind::kExtension:
        case ProgramElement::Kind::kFunctionPrototype:
        case ProgramElement::Kind::kInterfaceBlock:
        case ProgramElement::Kind::kModifiers:
        case ProgramElement::Kind::kStructDefinition:
            return false;

        case ProgramElement::Kind::kFunction:
            return this->visitStatementPtr(pe.template as<FunctionDefinition>().body());

        case ProgramElement::Kind::kGlobalVar:
            return this->visitStatementPtr(pe.template as<GlobalVarDeclaration>().declaration());

        default:
            SkUNREACHABLE;
    }
}

template class TProgramVisitor<ProgramVisitorTypes>;
template class TProgramVisitor<ProgramWriterTypes>;

}  // namespace SkSL
