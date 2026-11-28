/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.6 C++/Rust FFI bridge (Part 1 of 2 — `skia_sksl_core_sources`):
// Replaces 18 C++ files:
//   src/sksl/transform/SkSLAddConstToVarModifiers.cpp
//   src/sksl/transform/SkSLEliminateDeadFunctions.cpp
//   src/sksl/transform/SkSLEliminateDeadGlobalVariables.cpp
//   src/sksl/transform/SkSLEliminateDeadLocalVariables.cpp
//   src/sksl/transform/SkSLEliminateEmptyStatements.cpp
//   src/sksl/transform/SkSLEliminateUnnecessaryBraces.cpp
//   src/sksl/transform/SkSLEliminateUnreachableCode.cpp
//   src/sksl/transform/SkSLFindAndDeclareBuiltinFunctions.cpp
//   src/sksl/transform/SkSLFindAndDeclareBuiltinStructs.cpp
//   src/sksl/transform/SkSLFindAndDeclareBuiltinVariables.cpp
//   src/sksl/transform/SkSLHoistSwitchVarDeclarationsAtTopLevel.cpp
//   src/sksl/transform/SkSLRenamePrivateSymbols.cpp
//   src/sksl/transform/SkSLReplaceConstVarsWithLiterals.cpp
//   src/sksl/transform/SkSLReplaceSplatCastsWithSwizzles.cpp
//   src/sksl/transform/SkSLRewriteIndexedSwizzle.cpp
//   src/sksl/transform/SkSLTransform.cpp
//   src/sksl/tracing/SkSLDebugTracePriv.cpp
//   src/sksl/tracing/SkSLTraceHook.cpp

#include "include/core/SkPoint.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkTArray.h"
#include "src/core/SkTHash.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLFunctionPrototype.h"
#include "src/sksl/ir/SkSLIRHelpers.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/sksl/tracing/SkSLTraceHook.h"
#include "src/sksl/transform/SkSLProgramWriter.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

// ============================================================================
// Shared #[repr(C)] FFI structs (verified below with compile-time static_asserts)
// ============================================================================

struct SkiaRsLocalVarUsageInfo {
    bool var_exists;
    int8_t storage;
    uint8_t pad[2];
    int32_t read_count;
};

struct SkiaRsBraceElimDecision {
    int32_t action;
    uint32_t child_index;
};

struct SkiaRsUnreachableStmtNode {
    int32_t kind;
    bool is_default;
    uint8_t pad[3];
    uint32_t first_child;
    uint32_t child_count;
    uint32_t if_true_node;
    uint32_t if_false_node;
};

struct SkiaRsBuiltinFuncCandidate {
    uintptr_t def_id;
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* desc_ptr;
    size_t desc_len;
    int32_t call_count;
    bool is_builtin;
    int8_t intrinsic_kind;
    bool has_definition;
    uint8_t pad;
};

struct SkiaRsBuiltinVarCandidate {
    uintptr_t decl_id;
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t elem_kind;
    int32_t layout_builtin;
    bool is_builtin;
    bool has_decl;
    uint8_t pad[6];
};

struct SkiaRsIntrinsicCallCandidate {
    int8_t intrinsic_kind;
    uint8_t pad[3];
    int32_t call_count;
};

struct SkiaRsHoistStmtNode {
    int32_t kind;
    bool is_scope;
    bool has_value;
    bool is_const;
    uint8_t pad;
    uint32_t first_child;
    uint32_t child_count;
};

struct SkiaRsHoistVarAction {
    uint32_t node_id;
    int32_t replacement_kind;
};

struct SkiaRsSplatSwizzlePlan {
    bool should_replace;
    uint8_t count;
    int8_t components[4];
    uint8_t pad[2];
};

struct SkiaRsIndexedSwizzlePlan {
    bool valid;
    uint8_t pad[3];
    int32_t vec_columns;
    double vec_array[4];
};

struct SkiaRsSlotDebugInfo {
    const uint8_t* name_ptr;
    size_t name_len;
    uint8_t columns;
    uint8_t rows;
    uint8_t component_index;
    int8_t number_kind;
    int32_t group_index;
    int32_t line;
    int32_t fn_return_value;
};

struct SkiaRsStringSlice {
    const uint8_t* ptr;
    size_t len;
};

struct SkiaRsDeadLocalElimState;

static constexpr uint32_t kNoNode = std::numeric_limits<uint32_t>::max();

// ============================================================================
// MANDATORY compile-time static_asserts verifying EVERY shared enum & struct
// ============================================================================

// ModifierFlag discriminants
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kFlat) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoPerspective) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kHighp) == (1 << 6));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kMediump) == (1 << 7));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kLowp) == (1 << 8));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kBuffer) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kPixelLocal) == (1 << 12));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWorkgroup) == (1 << 13));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kExport) == (1 << 14));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kES3) == (1 << 15));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kPure) == (1 << 16));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kInline) == (1 << 17));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

// ProgramKind discriminants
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

// ProgramElementKind discriminants
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kExtension) == 0);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunction) == 1);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunctionPrototype) == 2);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kGlobalVar) == 3);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kInterfaceBlock) == 4);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kModifiers) == 5);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kStructDefinition) == 6);

// StatementKind discriminants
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

// ExpressionKind discriminants
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kBinary) == 25);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorSplat) == 34);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kIndex) == 40);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kLiteral) == 41);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kSwizzle) == 47);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kVariableReference) == 50);

// VariableStorage, Block::Kind, SwizzleComponent, Type::NumberKind
static_assert(sizeof(SkSL::VariableStorage) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kParameter) == 3);

static_assert(static_cast<int32_t>(SkSL::Block::Kind::kUnbracedBlock) == 0);
static_assert(static_cast<int32_t>(SkSL::Block::Kind::kBracedScope) == 1);
static_assert(static_cast<int32_t>(SkSL::Block::Kind::kCompoundStatement) == 2);

static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::X) == 0);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Y) == 1);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Z) == 2);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::W) == 3);

static_assert(sizeof(SkSL::Type::NumberKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

// ProgramInterface & RTFlip layout
static_assert(SkSL::ProgramInterface::kRTFlip_None == 0b0000'0000);
static_assert(SkSL::ProgramInterface::kRTFlip_FragCoord == 0b0000'0001);
static_assert(SkSL::ProgramInterface::kRTFlip_Clockwise == 0b0000'0010);
static_assert(SkSL::ProgramInterface::kRTFlip_Derivative == 0b0000'0100);
static_assert(sizeof(SkSL::ProgramInterface) == 4);
static_assert(offsetof(SkSL::ProgramInterface, fRTFlipUniform) == 0);
static_assert(offsetof(SkSL::ProgramInterface, fUseLastFragColor) == 1);
static_assert(offsetof(SkSL::ProgramInterface, fOutputSecondaryColor) == 2);
static_assert(offsetof(SkSL::ProgramInterface, fUseSubgroups) == 3);

// Builtin layout IDs
static_assert(SK_FRAGCOLOR_BUILTIN == 10001);
static_assert(SK_LASTFRAGCOLOR_BUILTIN == 10008);
static_assert(SK_SECONDARYFRAGCOLOR_BUILTIN == 10012);
static_assert(SK_FRAGCOORD_BUILTIN == 15);
static_assert(SK_CLOCKWISE_BUILTIN == 17);
static_assert(SK_SUBGROUPSIZE_BUILTIN == 36);
static_assert(SK_SUBGROUPID_BUILTIN == 40);
static_assert(SK_SUBGROUPINVOCATIONID_BUILTIN == 41);

// IntrinsicKind discriminants
static_assert(sizeof(SkSL::IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_dFdy_IntrinsicKind) == 23);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAdd_IntrinsicKind) == 87);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAll_IntrinsicKind) == 88);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAny_IntrinsicKind) == 89);
static_assert(static_cast<int8_t>(SkSL::k_subgroupBallot_IntrinsicKind) == 90);
static_assert(static_cast<int8_t>(SkSL::k_subgroupBroadcast_IntrinsicKind) == 91);
static_assert(static_cast<int8_t>(SkSL::k_subgroupBroadcastFirst_IntrinsicKind) == 92);
static_assert(static_cast<int8_t>(SkSL::k_subgroupExclusiveAdd_IntrinsicKind) == 93);
static_assert(static_cast<int8_t>(SkSL::k_subgroupInclusiveAdd_IntrinsicKind) == 94);
static_assert(static_cast<int8_t>(SkSL::k_subgroupMax_IntrinsicKind) == 95);
static_assert(static_cast<int8_t>(SkSL::k_subgroupMin_IntrinsicKind) == 96);
static_assert(static_cast<int8_t>(SkSL::k_subgroupShuffle_IntrinsicKind) == 97);

// TraceInfo & TraceInfo::Op layout
static_assert(sizeof(SkSL::TraceInfo::Op) == 4);
static_assert(static_cast<int32_t>(SkSL::TraceInfo::Op::kLine) == 0);
static_assert(static_cast<int32_t>(SkSL::TraceInfo::Op::kVar) == 1);
static_assert(static_cast<int32_t>(SkSL::TraceInfo::Op::kEnter) == 2);
static_assert(static_cast<int32_t>(SkSL::TraceInfo::Op::kExit) == 3);
static_assert(static_cast<int32_t>(SkSL::TraceInfo::Op::kScope) == 4);
static_assert(sizeof(SkSL::TraceInfo) == 12);
static_assert(offsetof(SkSL::TraceInfo, op) == 0);
static_assert(offsetof(SkSL::TraceInfo, data) == 4);

// FFI struct sizes & field offsets
static_assert(sizeof(SkiaRsLocalVarUsageInfo) == 8);
static_assert(offsetof(SkiaRsLocalVarUsageInfo, var_exists) == 0);
static_assert(offsetof(SkiaRsLocalVarUsageInfo, storage) == 1);
static_assert(offsetof(SkiaRsLocalVarUsageInfo, read_count) == 4);

static_assert(sizeof(SkiaRsBraceElimDecision) == 8);
static_assert(offsetof(SkiaRsBraceElimDecision, action) == 0);
static_assert(offsetof(SkiaRsBraceElimDecision, child_index) == 4);

static_assert(sizeof(SkiaRsUnreachableStmtNode) == 24);
static_assert(offsetof(SkiaRsUnreachableStmtNode, kind) == 0);
static_assert(offsetof(SkiaRsUnreachableStmtNode, is_default) == 4);
static_assert(offsetof(SkiaRsUnreachableStmtNode, first_child) == 8);
static_assert(offsetof(SkiaRsUnreachableStmtNode, child_count) == 12);
static_assert(offsetof(SkiaRsUnreachableStmtNode, if_true_node) == 16);
static_assert(offsetof(SkiaRsUnreachableStmtNode, if_false_node) == 20);

static_assert(sizeof(SkiaRsIntrinsicCallCandidate) == 8);
static_assert(offsetof(SkiaRsIntrinsicCallCandidate, intrinsic_kind) == 0);
static_assert(offsetof(SkiaRsIntrinsicCallCandidate, call_count) == 4);

static_assert(sizeof(SkiaRsHoistStmtNode) == 16);
static_assert(offsetof(SkiaRsHoistStmtNode, kind) == 0);
static_assert(offsetof(SkiaRsHoistStmtNode, is_scope) == 4);
static_assert(offsetof(SkiaRsHoistStmtNode, has_value) == 5);
static_assert(offsetof(SkiaRsHoistStmtNode, is_const) == 6);
static_assert(offsetof(SkiaRsHoistStmtNode, first_child) == 8);
static_assert(offsetof(SkiaRsHoistStmtNode, child_count) == 12);

static_assert(sizeof(SkiaRsHoistVarAction) == 8);
static_assert(offsetof(SkiaRsHoistVarAction, node_id) == 0);
static_assert(offsetof(SkiaRsHoistVarAction, replacement_kind) == 4);

static_assert(sizeof(SkiaRsSplatSwizzlePlan) == 8);
static_assert(offsetof(SkiaRsSplatSwizzlePlan, should_replace) == 0);
static_assert(offsetof(SkiaRsSplatSwizzlePlan, count) == 1);
static_assert(offsetof(SkiaRsSplatSwizzlePlan, components) == 2);

static_assert(sizeof(SkiaRsIndexedSwizzlePlan) == 40);
static_assert(offsetof(SkiaRsIndexedSwizzlePlan, valid) == 0);
static_assert(offsetof(SkiaRsIndexedSwizzlePlan, vec_columns) == 4);
static_assert(offsetof(SkiaRsIndexedSwizzlePlan, vec_array) == 8);

static_assert(sizeof(SkiaRsSlotDebugInfo) == 32);
static_assert(offsetof(SkiaRsSlotDebugInfo, name_ptr) == 0);
static_assert(offsetof(SkiaRsSlotDebugInfo, name_len) == 8);
static_assert(offsetof(SkiaRsSlotDebugInfo, columns) == 16);
static_assert(offsetof(SkiaRsSlotDebugInfo, rows) == 17);
static_assert(offsetof(SkiaRsSlotDebugInfo, component_index) == 18);
static_assert(offsetof(SkiaRsSlotDebugInfo, number_kind) == 19);
static_assert(offsetof(SkiaRsSlotDebugInfo, group_index) == 20);
static_assert(offsetof(SkiaRsSlotDebugInfo, line) == 24);
static_assert(offsetof(SkiaRsSlotDebugInfo, fn_return_value) == 28);

static_assert(sizeof(SkiaRsStringSlice) == 16);
static_assert(offsetof(SkiaRsStringSlice, ptr) == 0);
static_assert(offsetof(SkiaRsStringSlice, len) == 8);

static_assert(sizeof(SkiaRsBuiltinFuncCandidate) == 48);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, def_id) == 0);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, name_ptr) == 8);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, name_len) == 16);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, desc_ptr) == 24);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, desc_len) == 32);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, call_count) == 40);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, is_builtin) == 44);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, intrinsic_kind) == 45);
static_assert(offsetof(SkiaRsBuiltinFuncCandidate, has_definition) == 46);

static_assert(sizeof(SkiaRsBuiltinVarCandidate) == 40);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, decl_id) == 0);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, name_ptr) == 8);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, name_len) == 16);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, elem_kind) == 24);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, layout_builtin) == 28);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, is_builtin) == 32);
static_assert(offsetof(SkiaRsBuiltinVarCandidate, has_decl) == 33);

// ============================================================================
// Extern "C" declarations into skia-rs-ffi (sksl_transform.rs)
// ============================================================================

using StringCallback = void (*)(void* ctx, const uint8_t* ptr, size_t len);
using U32SliceCallback = void (*)(void* ctx, const uint32_t* ptr, size_t len);
using UsizeSliceCallback = void (*)(void* ctx, const uintptr_t* ptr, size_t len);
using HoistActionSliceCallback =
        void (*)(void* ctx, const SkiaRsHoistVarAction* ptr, size_t len);
using IsTakenCallback = bool (*)(void* ctx, const uint8_t* ptr, size_t len);

extern "C" {

int32_t skia_rs_sksl_transform_add_const_to_var_modifiers(
        int32_t flags, bool has_initial_value, bool is_compile_time_constant, int32_t write_count);

bool skia_rs_sksl_transform_should_eliminate_dead_function(
        int32_t element_kind, bool is_main, int32_t call_count, bool remove_dead_functions);

bool skia_rs_sksl_transform_should_eliminate_dead_global_variable(
        int32_t element_kind,
        const uint8_t* name_ptr,
        size_t name_len,
        bool is_dead,
        bool only_private_globals,
        bool remove_dead_variables);

bool skia_rs_sksl_transform_has_any_dead_local_variable(
        const SkiaRsLocalVarUsageInfo* vars, size_t count);

SkiaRsDeadLocalElimState* skia_rs_sksl_transform_dead_local_state_create();
void skia_rs_sksl_transform_dead_local_state_destroy(SkiaRsDeadLocalElimState* state);
int32_t skia_rs_sksl_transform_dead_local_state_on_var_decl(
        SkiaRsDeadLocalElimState* state,
        uintptr_t var_id,
        bool var_exists,
        int32_t read_count,
        int8_t storage,
        bool has_initial_value);
bool skia_rs_sksl_transform_dead_local_state_on_binary_assign(
        SkiaRsDeadLocalElimState* state, uintptr_t assigned_var_id);
bool skia_rs_sksl_transform_dead_local_state_is_dead(
        const SkiaRsDeadLocalElimState* state, uintptr_t var_id);
bool skia_rs_sksl_transform_dead_local_state_on_post_stmt(
        SkiaRsDeadLocalElimState* state, int32_t stmt_kind, bool expr_has_side_effects);
bool skia_rs_sksl_transform_dead_local_state_made_changes(const SkiaRsDeadLocalElimState* state);

void skia_rs_sksl_transform_filter_non_empty_indices(
        const bool* is_empty, size_t count, U32SliceCallback cb, void* ctx);

SkiaRsBraceElimDecision skia_rs_sksl_transform_classify_unnecessary_braces(
        const bool* child_is_empty, size_t count);

bool skia_rs_sksl_transform_needs_disambiguating_braces(
        int32_t stmt_kind, bool has_if_false, int32_t if_true_kind, bool inner_has_if_false);

void skia_rs_sksl_transform_compute_unreachable_statements(
        const SkiaRsUnreachableStmtNode* nodes,
        size_t node_count,
        const uint32_t* child_indices,
        size_t child_count,
        uint32_t root,
        U32SliceCallback cb,
        void* ctx);

void skia_rs_sksl_transform_find_builtin_functions_wave(
        const SkiaRsBuiltinFuncCandidate* candidates,
        size_t candidate_count,
        const uintptr_t* already_added,
        size_t already_added_count,
        bool force_no_rt_flip,
        bool* out_rt_flip_derivative,
        UsizeSliceCallback cb,
        void* ctx);

void skia_rs_sksl_transform_reverse_builtin_functions(
        const uintptr_t* added, size_t count, UsizeSliceCallback cb, void* ctx);

bool skia_rs_sksl_transform_contains_builtin_struct(const bool* is_builtin_flags, size_t count);

void skia_rs_sksl_transform_collect_used_builtin_structs(
        const int32_t* struct_counts, size_t count, U32SliceCallback cb, void* ctx);

void skia_rs_sksl_transform_analyze_builtin_variables(
        int8_t program_kind,
        bool force_no_rt_flip,
        SkSL::ProgramInterface initial_interface,
        bool has_implicit_frag_color,
        uintptr_t frag_decl_id,
        int32_t frag_elem_kind,
        const uint8_t* frag_name_ptr,
        size_t frag_name_len,
        const SkiaRsBuiltinVarCandidate* used_vars,
        size_t used_var_count,
        const SkiaRsIntrinsicCallCandidate* used_calls,
        size_t used_call_count,
        SkSL::ProgramInterface* out_interface,
        UsizeSliceCallback cb,
        void* ctx);

void skia_rs_sksl_transform_plan_hoist_switch_var_decls(
        const SkiaRsHoistStmtNode* nodes,
        size_t node_count,
        const uint32_t* child_indices,
        size_t child_count,
        const uint32_t* case_roots,
        size_t case_root_count,
        HoistActionSliceCallback cb,
        void* ctx);

bool skia_rs_sksl_transform_function_name_can_be_minified(
        int8_t program_kind,
        bool is_main,
        const uint8_t* name_ptr,
        size_t name_len,
        int32_t modifier_flags);

void skia_rs_sksl_transform_function_minify_prefix(
        int8_t program_kind, StringCallback cb, void* ctx);

void skia_rs_sksl_transform_find_short_name(
        const uint8_t* orig_name_ptr,
        size_t orig_name_len,
        const uint8_t* prefix_ptr,
        size_t prefix_len,
        IsTakenCallback is_taken_cb,
        void* is_taken_ctx,
        StringCallback out_cb,
        void* out_ctx);

bool skia_rs_sksl_transform_should_apply_function_rename(
        size_t short_name_len, size_t orig_name_len);

bool skia_rs_sksl_transform_should_minify_variable(const uint8_t* name_ptr, size_t name_len);

int32_t skia_rs_sksl_transform_strip_export_flag(int32_t flags);

bool skia_rs_sksl_transform_should_replace_const_var(
        bool var_exists,
        int32_t write_count,
        int32_t read_count,
        int32_t modifier_flags,
        bool has_initial_value,
        size_t var_desc_len,
        size_t var_name_len,
        size_t initial_value_desc_len);

SkiaRsSplatSwizzlePlan skia_rs_sksl_transform_plan_splat_cast_to_swizzle(
        int32_t expr_kind,
        int32_t arg_kind,
        bool arg_is_float,
        bool arg_high_precision,
        int32_t splat_columns);

SkiaRsIndexedSwizzlePlan skia_rs_sksl_transform_plan_rewrite_indexed_swizzle(
        int32_t base_expr_kind, const int8_t* components, size_t component_count);

void skia_rs_sksl_trace_get_slot_component_suffix(
        uint8_t columns, uint8_t rows, uint8_t component_index, StringCallback cb, void* ctx);

double skia_rs_sksl_trace_interpret_value_bits(int8_t number_kind, int32_t value_bits);

void skia_rs_sksl_trace_slot_value_to_string(
        int8_t number_kind, double value, StringCallback cb, void* ctx);

void skia_rs_sksl_trace_get_slot_value(
        int8_t number_kind, int32_t value_bits, StringCallback cb, void* ctx);

void skia_rs_sksl_trace_split_source_lines(
        const uint8_t* source_ptr, size_t source_len, StringCallback cb, void* ctx);

void skia_rs_sksl_trace_dump(
        const SkiaRsSlotDebugInfo* slots,
        size_t slot_count,
        const SkiaRsStringSlice* funcs,
        size_t func_count,
        const SkSL::TraceInfo* trace,
        size_t trace_count,
        StringCallback cb,
        void* ctx);

SkSL::TraceInfo skia_rs_sksl_trace_make_op(int32_t op, int32_t d0, int32_t d1);

}  // extern "C"

// ============================================================================
// Callback helpers
// ============================================================================

void copy_string_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<std::string*>(ctx);
    if (ptr && len > 0) {
        out->assign(reinterpret_cast<const char*>(ptr), len);
    } else {
        out->clear();
    }
}

void push_line_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<std::vector<std::string>*>(ctx);
    if (ptr && len > 0) {
        out->emplace_back(reinterpret_cast<const char*>(ptr), len);
    } else {
        out->emplace_back();
    }
}

void write_stream_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* stream = static_cast<SkWStream*>(ctx);
    if (stream && ptr && len > 0) {
        stream->write(ptr, len);
    }
}

void copy_u32_vec_cb(void* ctx, const uint32_t* ptr, size_t len) {
    auto* out = static_cast<std::vector<uint32_t>*>(ctx);
    if (ptr && len > 0) {
        out->assign(ptr, ptr + len);
    } else {
        out->clear();
    }
}

void copy_usize_vec_cb(void* ctx, const uintptr_t* ptr, size_t len) {
    auto* out = static_cast<std::vector<uintptr_t>*>(ctx);
    if (ptr && len > 0) {
        out->assign(ptr, ptr + len);
    } else {
        out->clear();
    }
}

void copy_hoist_actions_cb(void* ctx, const SkiaRsHoistVarAction* ptr, size_t len) {
    auto* out = static_cast<std::vector<SkiaRsHoistVarAction>*>(ctx);
    if (ptr && len > 0) {
        out->assign(ptr, ptr + len);
    } else {
        out->clear();
    }
}

}  // namespace

namespace SkSL {

// ============================================================================
// 1. Transform::AddConstToVarModifiers
// ============================================================================

ModifierFlags Transform::AddConstToVarModifiers(const Variable& var,
                                                const Expression* initialValue,
                                                const ProgramUsage* usage) {
    ModifierFlags flags = var.modifierFlags();
    bool hasInit = (initialValue != nullptr);
    bool isConstInit = hasInit && Analysis::IsCompileTimeConstant(*initialValue);
    int32_t writeCount = usage->get(var).fWrite;
    int32_t outFlags = skia_rs_sksl_transform_add_const_to_var_modifiers(
            static_cast<int32_t>(flags.value()), hasInit, isConstInit, writeCount);
    return ModifierFlags(static_cast<ModifierFlag>(outFlags));
}

// ============================================================================
// 2. Transform::EliminateDeadFunctions
// ============================================================================

static bool dead_function_predicate_rust(const ProgramElement* element,
                                         ProgramUsage* usage,
                                         bool removeDeadFunctions) {
    bool isMain = false;
    int32_t callCount = 0;
    if (element->is<FunctionDefinition>()) {
        const FunctionDefinition& fn = element->as<FunctionDefinition>();
        isMain = fn.declaration().isMain();
        callCount = usage->get(fn.declaration());
    }
    if (!skia_rs_sksl_transform_should_eliminate_dead_function(
                static_cast<int32_t>(element->kind()), isMain, callCount, removeDeadFunctions)) {
        return false;
    }
    usage->remove(*element);
    return true;
}

bool Transform::EliminateDeadFunctions(Program& program) {
    ProgramUsage* usage = program.fUsage.get();
    size_t numOwnedElements = program.fOwnedElements.size();
    size_t numSharedElements = program.fSharedElements.size();
    bool remove = program.fConfig->fSettings.fRemoveDeadFunctions;

    if (remove) {
        program.fOwnedElements.erase(
                std::remove_if(program.fOwnedElements.begin(),
                               program.fOwnedElements.end(),
                               [&](const std::unique_ptr<ProgramElement>& pe) {
                                   return dead_function_predicate_rust(pe.get(), usage, remove);
                               }),
                program.fOwnedElements.end());
        program.fSharedElements.erase(
                std::remove_if(program.fSharedElements.begin(),
                               program.fSharedElements.end(),
                               [&](const ProgramElement* pe) {
                                   return dead_function_predicate_rust(pe, usage, remove);
                               }),
                program.fSharedElements.end());
    }
    return program.fOwnedElements.size() < numOwnedElements ||
           program.fSharedElements.size() < numSharedElements;
}

bool Transform::EliminateDeadFunctions(const Context& context,
                                       Module& module,
                                       ProgramUsage* usage) {
    size_t numElements = module.fElements.size();
    bool remove = context.fConfig->fSettings.fRemoveDeadFunctions;

    if (remove) {
        module.fElements.erase(
                std::remove_if(module.fElements.begin(),
                               module.fElements.end(),
                               [&](const std::unique_ptr<ProgramElement>& pe) {
                                   return dead_function_predicate_rust(pe.get(), usage, remove);
                               }),
                module.fElements.end());
    }
    return module.fElements.size() < numElements;
}

// ============================================================================
// 3. Transform::EliminateDeadGlobalVariables
// ============================================================================

static bool is_dead_global_rust(const ProgramElement& element,
                                ProgramUsage* usage,
                                bool onlyPrivateGlobals,
                                bool removeDeadVariables) {
    std::string_view name;
    bool isDead = false;
    const VarDeclaration* varDeclPtr = nullptr;
    if (element.is<GlobalVarDeclaration>()) {
        const VarDeclaration& varDecl = element.as<GlobalVarDeclaration>().varDeclaration();
        varDeclPtr = &varDecl;
        name = varDecl.var()->name();
        isDead = usage->isDead(*varDecl.var());
    }
    if (!skia_rs_sksl_transform_should_eliminate_dead_global_variable(
                static_cast<int32_t>(element.kind()),
                reinterpret_cast<const uint8_t*>(name.data()),
                name.size(),
                isDead,
                onlyPrivateGlobals,
                removeDeadVariables)) {
        return false;
    }
    usage->remove(varDeclPtr);
    return true;
}

bool Transform::EliminateDeadGlobalVariables(const Context& context,
                                             Module& module,
                                             ProgramUsage* usage,
                                             bool onlyPrivateGlobals) {
    size_t numElements = module.fElements.size();
    bool remove = context.fConfig->fSettings.fRemoveDeadVariables;
    if (remove) {
        module.fElements.erase(
                std::remove_if(module.fElements.begin(),
                               module.fElements.end(),
                               [&](const std::unique_ptr<ProgramElement>& pe) {
                                   return is_dead_global_rust(
                                           *pe, usage, onlyPrivateGlobals, remove);
                               }),
                module.fElements.end());
    }
    return module.fElements.size() < numElements;
}

bool Transform::EliminateDeadGlobalVariables(Program& program) {
    size_t numOwnedElements = program.fOwnedElements.size();
    size_t numSharedElements = program.fSharedElements.size();
    bool remove = program.fConfig->fSettings.fRemoveDeadVariables;
    if (remove) {
        program.fOwnedElements.erase(
                std::remove_if(program.fOwnedElements.begin(),
                               program.fOwnedElements.end(),
                               [&](const std::unique_ptr<ProgramElement>& pe) {
                                   return is_dead_global_rust(
                                           *pe, program.fUsage.get(), false, remove);
                               }),
                program.fOwnedElements.end());
        program.fSharedElements.erase(
                std::remove_if(program.fSharedElements.begin(),
                               program.fSharedElements.end(),
                               [&](const ProgramElement* pe) {
                                   return is_dead_global_rust(
                                           *pe, program.fUsage.get(), false, remove);
                               }),
                program.fSharedElements.end());
    }
    return program.fOwnedElements.size() < numOwnedElements ||
           program.fSharedElements.size() < numSharedElements;
}

// ============================================================================
// 4. Transform::EliminateDeadLocalVariables
// ============================================================================

static bool eliminate_dead_local_variables_rust(const Context& context,
                                                SkSpan<std::unique_ptr<ProgramElement>> elements,
                                                ProgramUsage* usage) {
    std::vector<SkiaRsLocalVarUsageInfo> infos;
    infos.reserve(usage->fVariableCounts.count());
    for (const auto& [var, counts] : usage->fVariableCounts) {
        infos.push_back(SkiaRsLocalVarUsageInfo{
                counts.fVarExists != 0,
                static_cast<int8_t>(var->storage()),
                {0, 0},
                counts.fRead,
        });
    }
    if (!skia_rs_sksl_transform_has_any_dead_local_variable(infos.data(), infos.size())) {
        return false;
    }

    struct DeadLocalElimVisitor : public ProgramWriter {
        DeadLocalElimVisitor(const Context& ctx, ProgramUsage* u)
                : fContext(ctx)
                , fUsage(u)
                , fState(skia_rs_sksl_transform_dead_local_state_create()) {}

        ~DeadLocalElimVisitor() override {
            skia_rs_sksl_transform_dead_local_state_destroy(fState);
        }

        using ProgramWriter::visitProgramElement;

        bool visitExpressionPtr(std::unique_ptr<Expression>& expr) override {
            if (expr->is<BinaryExpression>()) {
                BinaryExpression& binary = expr->as<BinaryExpression>();
                if (VariableReference* assignedVar = binary.isAssignmentIntoVariable()) {
                    if (skia_rs_sksl_transform_dead_local_state_on_binary_assign(
                                fState, reinterpret_cast<uintptr_t>(assignedVar->variable()))) {
                        fUsage->remove(expr.get());
                        expr = std::move(binary.right());
                        fUsage->add(expr.get());
                        return this->visitExpressionPtr(expr);
                    }
                }
            }
            if (expr->is<VariableReference>()) {
                SkASSERT(!skia_rs_sksl_transform_dead_local_state_is_dead(
                        fState,
                        reinterpret_cast<uintptr_t>(expr->as<VariableReference>().variable())));
            }
            return INHERITED::visitExpressionPtr(expr);
        }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            if (stmt->is<VarDeclaration>()) {
                VarDeclaration& varDecl = stmt->as<VarDeclaration>();
                const Variable* var = varDecl.var();
                ProgramUsage::VariableCounts* counts = fUsage->fVariableCounts.find(var);
                SkASSERT(counts);
                SkASSERT(counts->fVarExists);
                int32_t action = skia_rs_sksl_transform_dead_local_state_on_var_decl(
                        fState,
                        reinterpret_cast<uintptr_t>(var),
                        counts->fVarExists,
                        counts->fRead,
                        static_cast<int8_t>(var->storage()),
                        var->initialValue() != nullptr);
                if (action == 1) {
                    fUsage->remove(stmt.get());
                    stmt = ExpressionStatement::Make(fContext, std::move(varDecl.value()));
                    fUsage->add(stmt.get());
                    return this->visitStatementPtr(stmt);
                } else if (action == 2) {
                    fUsage->remove(stmt.get());
                    stmt = Nop::Make();
                    return this->visitStatementPtr(stmt);
                }
            }

            bool result = INHERITED::visitStatementPtr(stmt);

            bool hasSideEffects = true;
            if (stmt->is<ExpressionStatement>()) {
                hasSideEffects = Analysis::HasSideEffects(*stmt->as<ExpressionStatement>().expression());
            }
            if (skia_rs_sksl_transform_dead_local_state_on_post_stmt(
                        fState, static_cast<int32_t>(stmt->kind()), hasSideEffects)) {
                fUsage->remove(stmt.get());
                stmt = Nop::Make();
            }

            return result;
        }

        bool madeChanges() const {
            return skia_rs_sksl_transform_dead_local_state_made_changes(fState);
        }

        const Context& fContext;
        ProgramUsage* fUsage;
        SkiaRsDeadLocalElimState* fState;
        using INHERITED = ProgramWriter;
    };

    DeadLocalElimVisitor visitor(context, usage);
    for (std::unique_ptr<ProgramElement>& pe : elements) {
        if (pe->is<FunctionDefinition>()) {
            visitor.visitProgramElement(*pe);
        }
    }
    return visitor.madeChanges();
}

bool Transform::EliminateDeadLocalVariables(const Context& context,
                                            Module& module,
                                            ProgramUsage* usage) {
    return eliminate_dead_local_variables_rust(context, SkSpan(module.fElements), usage);
}

bool Transform::EliminateDeadLocalVariables(Program& program) {
    return program.fConfig->fSettings.fRemoveDeadVariables
                   ? eliminate_dead_local_variables_rust(*program.fContext,
                                                         SkSpan(program.fOwnedElements),
                                                         program.fUsage.get())
                   : false;
}

// ============================================================================
// 5. Transform::EliminateEmptyStatements
// ============================================================================

void Transform::EliminateEmptyStatements(Module& module) {
    class EmptyStatementEliminator : public ProgramWriter {
    public:
        bool visitExpressionPtr(std::unique_ptr<Expression>&) override { return false; }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            INHERITED::visitStatementPtr(stmt);

            if (stmt->is<Block>()) {
                StatementArray& children = stmt->as<Block>().children();
                const size_t n = static_cast<size_t>(children.size());
                std::vector<bool> emptyFlags(n);
                for (size_t i = 0; i < n; ++i) {
                    emptyFlags[i] = children[i]->isEmpty();
                }
                // `std::vector<bool>` is bit-packed; copy to plain bool buffer for FFI.
                std::vector<uint8_t> plainFlags(n);
                for (size_t i = 0; i < n; ++i) {
                    plainFlags[i] = emptyFlags[i] ? 1 : 0;
                }
                std::vector<uint32_t> keptIndices;
                skia_rs_sksl_transform_filter_non_empty_indices(
                        reinterpret_cast<const bool*>(plainFlags.data()),
                        n,
                        copy_u32_vec_cb,
                        &keptIndices);
                if (keptIndices.size() < n) {
                    StatementArray filtered;
                    filtered.reserve_exact(static_cast<int>(keptIndices.size()));
                    for (uint32_t idx : keptIndices) {
                        filtered.push_back(std::move(children[idx]));
                    }
                    children = std::move(filtered);
                }
            }
            return false;
        }

        using INHERITED = ProgramWriter;
    };

    for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
        if (pe->is<FunctionDefinition>()) {
            EmptyStatementEliminator visitor;
            visitor.visitStatementPtr(pe->as<FunctionDefinition>().body());
        }
    }
}

// ============================================================================
// 6. Transform::EliminateUnnecessaryBraces
// ============================================================================

void Transform::EliminateUnnecessaryBraces(const Context& context, Module& module) {
    class UnnecessaryBraceEliminator : public ProgramWriter {
    public:
        bool visitExpressionPtr(std::unique_ptr<Expression>&) override { return false; }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            INHERITED::visitStatementPtr(stmt);

            switch (stmt->kind()) {
                case StatementKind::kIf: {
                    IfStatement& ifStmt = stmt->as<IfStatement>();
                    EliminateBracesFrom(ifStmt.ifTrue());
                    EliminateBracesFrom(ifStmt.ifFalse());
                    break;
                }
                case StatementKind::kFor: {
                    EliminateBracesFrom(stmt->as<ForStatement>().statement());
                    break;
                }
                case StatementKind::kDo: {
                    EliminateBracesFrom(stmt->as<DoStatement>().statement());
                    break;
                }
                default:
                    break;
            }
            return false;
        }

        static void EliminateBracesFrom(std::unique_ptr<Statement>& stmt) {
            if (!stmt || !stmt->is<Block>()) {
                return;
            }
            Block& block = stmt->as<Block>();
            const size_t n = static_cast<size_t>(block.children().size());
            std::vector<uint8_t> emptyFlags(n);
            for (size_t i = 0; i < n; ++i) {
                emptyFlags[i] = block.children()[i]->isEmpty() ? 1 : 0;
            }
            SkiaRsBraceElimDecision decision =
                    skia_rs_sksl_transform_classify_unnecessary_braces(
                            reinterpret_cast<const bool*>(emptyFlags.data()), n);
            if (decision.action == 1) {
                stmt = Nop::Make();
            } else if (decision.action == 2) {
                stmt = std::move(block.children()[decision.child_index]);
            }
        }

        using INHERITED = ProgramWriter;
    };

    class RequiredBraceWriter : public ProgramWriter {
    public:
        explicit RequiredBraceWriter(const Context& ctx) : fContext(ctx) {}

        bool visitExpressionPtr(std::unique_ptr<Expression>&) override { return false; }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            INHERITED::visitStatementPtr(stmt);

            if (stmt->is<IfStatement>()) {
                IfStatement& outer = stmt->as<IfStatement>();
                bool hasIfFalse = outer.ifFalse() != nullptr;
                int32_t ifTrueKind = outer.ifTrue()
                                             ? static_cast<int32_t>(outer.ifTrue()->kind())
                                             : -1;
                bool innerHasIfFalse =
                        (outer.ifTrue() && outer.ifTrue()->is<IfStatement>() &&
                         outer.ifTrue()->as<IfStatement>().ifFalse() != nullptr);

                if (skia_rs_sksl_transform_needs_disambiguating_braces(
                            static_cast<int32_t>(stmt->kind()),
                            hasIfFalse,
                            ifTrueKind,
                            innerHasIfFalse)) {
                    StatementArray blockStmts;
                    blockStmts.push_back(std::move(outer.ifTrue()));
                    Position stmtPosition = blockStmts.front()->position();
                    std::unique_ptr<Statement> bracedIfTrue =
                            Block::MakeBlock(stmtPosition, std::move(blockStmts));
                    stmt = IfStatement::Make(fContext,
                                             outer.position(),
                                             std::move(outer.test()),
                                             std::move(bracedIfTrue),
                                             std::move(outer.ifFalse()));
                }
            }
            return false;
        }

        const Context& fContext;
        using INHERITED = ProgramWriter;
    };

    for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
        if (pe->is<FunctionDefinition>()) {
            UnnecessaryBraceEliminator eliminator;
            eliminator.visitStatementPtr(pe->as<FunctionDefinition>().body());

            RequiredBraceWriter writer(context);
            writer.visitStatementPtr(pe->as<FunctionDefinition>().body());
        }
    }
}

// ============================================================================
// 7. Transform::EliminateUnreachableCode
// ============================================================================

struct UnreachableTreeBuilder {
    std::vector<SkiaRsUnreachableStmtNode> nodes;
    std::vector<uint32_t> childIndices;
    std::vector<std::unique_ptr<Statement>*> nodePtrs;

    uint32_t addStatement(std::unique_ptr<Statement>& stmt) {
        if (!stmt) {
            return kNoNode;
        }
        uint32_t myId = static_cast<uint32_t>(nodes.size());
        SkiaRsUnreachableStmtNode node{};
        node.kind = static_cast<int32_t>(stmt->kind());
        node.is_default = false;
        node.first_child = 0;
        node.child_count = 0;
        node.if_true_node = kNoNode;
        node.if_false_node = kNoNode;
        nodes.push_back(node);
        nodePtrs.push_back(&stmt);

        std::vector<uint32_t> localChildren;
        switch (stmt->kind()) {
            case StatementKind::kBlock: {
                for (std::unique_ptr<Statement>& child : stmt->as<Block>().children()) {
                    if (child) {
                        localChildren.push_back(this->addStatement(child));
                    }
                }
                break;
            }
            case StatementKind::kDo: {
                DoStatement& d = stmt->as<DoStatement>();
                if (d.statement()) {
                    localChildren.push_back(this->addStatement(d.statement()));
                }
                break;
            }
            case StatementKind::kFor: {
                ForStatement& f = stmt->as<ForStatement>();
                if (f.initializer()) {
                    localChildren.push_back(this->addStatement(f.initializer()));
                }
                if (f.statement()) {
                    localChildren.push_back(this->addStatement(f.statement()));
                }
                break;
            }
            case StatementKind::kIf: {
                IfStatement& i = stmt->as<IfStatement>();
                uint32_t tNode = i.ifTrue() ? this->addStatement(i.ifTrue()) : kNoNode;
                uint32_t fNode = i.ifFalse() ? this->addStatement(i.ifFalse()) : kNoNode;
                nodes[myId].if_true_node = tNode;
                nodes[myId].if_false_node = fNode;
                break;
            }
            case StatementKind::kSwitch: {
                SwitchStatement& sw = stmt->as<SwitchStatement>();
                for (std::unique_ptr<Statement>& c : sw.cases()) {
                    if (c) {
                        localChildren.push_back(this->addStatement(c));
                    }
                }
                break;
            }
            case StatementKind::kSwitchCase: {
                SwitchCase& sc = stmt->as<SwitchCase>();
                nodes[myId].is_default = sc.isDefault();
                if (sc.statement()) {
                    localChildren.push_back(this->addStatement(sc.statement()));
                }
                break;
            }
            default:
                break;
        }

        if (!localChildren.empty()) {
            nodes[myId].first_child = static_cast<uint32_t>(childIndices.size());
            nodes[myId].child_count = static_cast<uint32_t>(localChildren.size());
            childIndices.insert(childIndices.end(), localChildren.begin(), localChildren.end());
        }
        return myId;
    }
};

static void eliminate_unreachable_code_rust(SkSpan<std::unique_ptr<ProgramElement>> elements,
                                            ProgramUsage* usage) {
    for (std::unique_ptr<ProgramElement>& pe : elements) {
        if (!pe->is<FunctionDefinition>()) {
            continue;
        }
        UnreachableTreeBuilder builder;
        uint32_t root = builder.addStatement(pe->as<FunctionDefinition>().body());
        std::vector<uint32_t> deadNodes;
        skia_rs_sksl_transform_compute_unreachable_statements(
                builder.nodes.data(),
                builder.nodes.size(),
                builder.childIndices.data(),
                builder.childIndices.size(),
                root,
                copy_u32_vec_cb,
                &deadNodes);
        for (uint32_t deadId : deadNodes) {
            std::unique_ptr<Statement>& stmt = *builder.nodePtrs[deadId];
            usage->remove(stmt.get());
            stmt = Nop::Make();
        }
    }
}

void Transform::EliminateUnreachableCode(Module& module, ProgramUsage* usage) {
    eliminate_unreachable_code_rust(SkSpan(module.fElements), usage);
}

void Transform::EliminateUnreachableCode(Program& program) {
    eliminate_unreachable_code_rust(SkSpan(program.fOwnedElements), program.fUsage.get());
}

// ============================================================================
// 8. Transform::FindAndDeclareBuiltinFunctions
// ============================================================================

void Transform::FindAndDeclareBuiltinFunctions(Program& program) {
    ProgramUsage* usage = program.fUsage.get();
    Context& context = *program.fContext;
    bool forceNoRTFlip = context.fConfig->fSettings.fForceNoRTFlip;

    std::vector<uintptr_t> addedIds;
    for (;;) {
        size_t numBuiltinsAtStart = addedIds.size();

        std::vector<std::string> ownedDescs;
        ownedDescs.reserve(usage->fCallCounts.count());
        std::vector<SkiaRsBuiltinFuncCandidate> candidates;
        candidates.reserve(usage->fCallCounts.count());

        for (const auto& [symbol, count] : usage->fCallCounts) {
            const FunctionDeclaration& fn = symbol->as<FunctionDeclaration>();
            const FunctionDefinition* def = fn.definition();
            std::string_view name = fn.name();
            std::string_view desc;
            if (fn.isBuiltin() && count != 0 && def) {
                ownedDescs.push_back(fn.description());
                desc = ownedDescs.back();
            }
            candidates.push_back(SkiaRsBuiltinFuncCandidate{
                    reinterpret_cast<uintptr_t>(def),
                    reinterpret_cast<const uint8_t*>(name.data()),
                    name.size(),
                    reinterpret_cast<const uint8_t*>(desc.data()),
                    desc.size(),
                    count,
                    fn.isBuiltin(),
                    static_cast<int8_t>(fn.intrinsicKind()),
                    def != nullptr,
                    0,
            });
        }

        bool rtFlipDeriv = false;
        std::vector<uintptr_t> waveIds;
        skia_rs_sksl_transform_find_builtin_functions_wave(
                candidates.data(),
                candidates.size(),
                addedIds.data(),
                addedIds.size(),
                forceNoRTFlip,
                &rtFlipDeriv,
                copy_usize_vec_cb,
                &waveIds);

        if (rtFlipDeriv) {
            program.fInterface.fRTFlipUniform |= Program::Interface::kRTFlip_Derivative;
        }
        if (waveIds.empty()) {
            break;
        }
        addedIds.insert(addedIds.end(), waveIds.begin(), waveIds.end());

        int usageCallCounts = usage->fCallCounts.count();
        for (size_t index = numBuiltinsAtStart; index < addedIds.size(); ++index) {
            const auto* def = reinterpret_cast<const FunctionDefinition*>(addedIds[index]);
            usage->add(*def);
        }
        if (usage->fCallCounts.count() == usageCallCounts) {
            break;
        }
    }

    if (!addedIds.empty()) {
        std::vector<uintptr_t> reversedIds;
        skia_rs_sksl_transform_reverse_builtin_functions(
                addedIds.data(), addedIds.size(), copy_usize_vec_cb, &reversedIds);
        std::vector<const ProgramElement*> prepended;
        prepended.reserve(reversedIds.size());
        for (uintptr_t id : reversedIds) {
            prepended.push_back(reinterpret_cast<const FunctionDefinition*>(id));
        }
        program.fSharedElements.insert(
                program.fSharedElements.begin(), prepended.begin(), prepended.end());
    }
}

// ============================================================================
// 9. Transform::FindAndDeclareBuiltinStructs
// ============================================================================

static void collect_module_struct_defs(
        const Program& program,
        const Module& module,
        std::vector<const ProgramElement*>* allStructDefs,
        std::vector<int32_t>* allStructCounts) {
    if (module.fParent) {
        collect_module_struct_defs(program, *module.fParent, allStructDefs, allStructCounts);
    }
    for (const std::unique_ptr<ProgramElement>& elem : module.fElements) {
        if (elem->is<StructDefinition>()) {
            const StructDefinition& structDef = elem->as<StructDefinition>();
            int* count = program.fUsage->fStructCounts.find(&structDef.type());
            allStructDefs->push_back(&structDef);
            allStructCounts->push_back(count ? *count : 0);
        }
    }
}

void Transform::FindAndDeclareBuiltinStructs(Program& program) {
    std::vector<uint8_t> builtinFlags;
    builtinFlags.reserve(program.fUsage->fStructCounts.count());
    for (const auto& [symbol, count] : program.fUsage->fStructCounts) {
        builtinFlags.push_back(symbol->as<Type>().isBuiltin() ? 1 : 0);
    }
    if (!skia_rs_sksl_transform_contains_builtin_struct(
                reinterpret_cast<const bool*>(builtinFlags.data()), builtinFlags.size())) {
        return;
    }

    std::vector<const ProgramElement*> allStructDefs;
    std::vector<int32_t> allStructCounts;
    collect_module_struct_defs(
            program, *program.fContext->fModule, &allStructDefs, &allStructCounts);

    std::vector<uint32_t> usedIndices;
    skia_rs_sksl_transform_collect_used_builtin_structs(
            allStructCounts.data(), allStructCounts.size(), copy_u32_vec_cb, &usedIndices);

    std::vector<const ProgramElement*> addedStructDefs;
    addedStructDefs.reserve(usedIndices.size());
    for (uint32_t idx : usedIndices) {
        addedStructDefs.push_back(allStructDefs[idx]);
    }

    program.fSharedElements.insert(
            program.fSharedElements.begin(), addedStructDefs.begin(), addedStructDefs.end());

    for (const ProgramElement* element : addedStructDefs) {
        program.fUsage->add(*element);
    }
}

// ============================================================================
// 10. Transform::FindAndDeclareBuiltinVariables
// ============================================================================

static void extract_decl_info(const Variable& var,
                              const ProgramElement** outDecl,
                              int32_t* outKind,
                              std::string_view* outName) {
    if (const GlobalVarDeclaration* decl = var.globalVarDeclaration()) {
        *outDecl = decl;
        *outKind = static_cast<int32_t>(decl->kind());
        *outName = decl->varDeclaration().var()->name();
    } else if (const InterfaceBlock* block = var.interfaceBlock()) {
        *outDecl = block;
        *outKind = static_cast<int32_t>(block->kind());
        *outName = block->instanceName();
    } else {
        SkASSERTF(var.storage() != VariableStorage::kGlobal &&
                          var.storage() != VariableStorage::kInterfaceBlock,
                  "%.*s",
                  static_cast<int>(var.name().size()),
                  var.name().data());
        *outDecl = nullptr;
        *outKind = 0;
        *outName = {};
    }
}

void Transform::FindAndDeclareBuiltinVariables(Program& program) {
    const Context& context = *program.fContext;
    const SymbolTable& symbols = *program.fSymbols;

    // Check if fragment main() returns half4 -> implicit sk_FragColor write.
    bool hasImplicitFragColor = false;
    uintptr_t fragDeclId = 0;
    int32_t fragElemKind = 0;
    std::string_view fragName;
    if (ProgramConfig::IsFragment(program.fConfig->fKind)) {
        for (const std::unique_ptr<ProgramElement>& pe : program.fOwnedElements) {
            if (!pe->is<FunctionDefinition>()) {
                continue;
            }
            const FunctionDefinition& funcDef = pe->as<FunctionDefinition>();
            if (funcDef.declaration().isMain()) {
                if (funcDef.declaration().returnType().matches(*context.fTypes.fHalf4)) {
                    const Symbol* sym = symbols.findBuiltinSymbol(Compiler::FRAGCOLOR_NAME);
                    if (sym && sym->is<Variable>()) {
                        const ProgramElement* decl = nullptr;
                        extract_decl_info(sym->as<Variable>(), &decl, &fragElemKind, &fragName);
                        if (decl) {
                            hasImplicitFragColor = true;
                            fragDeclId = reinterpret_cast<uintptr_t>(decl);
                        }
                    }
                }
                break;
            }
        }
    }

    std::vector<SkiaRsBuiltinVarCandidate> varCandidates;
    varCandidates.reserve(program.fUsage->fVariableCounts.count());
    for (const auto& [var, counts] : program.fUsage->fVariableCounts) {
        const ProgramElement* decl = nullptr;
        int32_t elemKind = 0;
        std::string_view declName;
        if (var->isBuiltin()) {
            extract_decl_info(*var, &decl, &elemKind, &declName);
        }
        varCandidates.push_back(SkiaRsBuiltinVarCandidate{
                reinterpret_cast<uintptr_t>(decl),
                reinterpret_cast<const uint8_t*>(declName.data()),
                declName.size(),
                elemKind,
                var->isBuiltin() ? var->layout().fBuiltin : -1,
                var->isBuiltin(),
                decl != nullptr,
                {0, 0, 0, 0, 0, 0},
        });
    }

    std::vector<SkiaRsIntrinsicCallCandidate> callCandidates;
    callCandidates.reserve(program.fUsage->fCallCounts.count());
    for (const auto& [fn, count] : program.fUsage->fCallCounts) {
        callCandidates.push_back(SkiaRsIntrinsicCallCandidate{
                static_cast<int8_t>(fn->as<FunctionDeclaration>().intrinsicKind()),
                {0, 0, 0},
                count,
        });
    }

    std::vector<uintptr_t> sortedDeclIds;
    ProgramInterface updatedInterface = program.fInterface;
    skia_rs_sksl_transform_analyze_builtin_variables(
            static_cast<int8_t>(program.fConfig->fKind),
            context.fConfig->fSettings.fForceNoRTFlip,
            program.fInterface,
            hasImplicitFragColor,
            fragDeclId,
            fragElemKind,
            reinterpret_cast<const uint8_t*>(fragName.data()),
            fragName.size(),
            varCandidates.data(),
            varCandidates.size(),
            callCandidates.data(),
            callCandidates.size(),
            &updatedInterface,
            copy_usize_vec_cb,
            &sortedDeclIds);

    program.fInterface = updatedInterface;

    std::vector<const ProgramElement*> newElements;
    newElements.reserve(sortedDeclIds.size());
    for (uintptr_t id : sortedDeclIds) {
        newElements.push_back(reinterpret_cast<const ProgramElement*>(id));
    }

    program.fSharedElements.insert(
            program.fSharedElements.begin(), newElements.begin(), newElements.end());

    for (const ProgramElement* element : newElements) {
        program.fUsage->add(*element);
    }
}

// ============================================================================
// 11. Transform::HoistSwitchVarDeclarationsAtTopLevel
// ============================================================================

struct HoistTreeBuilder {
    std::vector<SkiaRsHoistStmtNode> nodes;
    std::vector<uint32_t> childIndices;
    std::vector<std::unique_ptr<Statement>*> nodePtrs;

    uint32_t addStatement(std::unique_ptr<Statement>& stmt) {
        if (!stmt) {
            return kNoNode;
        }
        uint32_t myId = static_cast<uint32_t>(nodes.size());
        SkiaRsHoistStmtNode node{};
        node.kind = static_cast<int32_t>(stmt->kind());
        node.is_scope = false;
        node.has_value = false;
        node.is_const = false;
        node.first_child = 0;
        node.child_count = 0;
        nodes.push_back(node);
        nodePtrs.push_back(&stmt);

        std::vector<uint32_t> localChildren;
        switch (stmt->kind()) {
            case StatementKind::kSwitchCase: {
                SwitchCase& sc = stmt->as<SwitchCase>();
                if (sc.statement()) {
                    localChildren.push_back(this->addStatement(sc.statement()));
                }
                break;
            }
            case StatementKind::kBlock: {
                Block& b = stmt->as<Block>();
                nodes[myId].is_scope = b.isScope();
                if (!b.isScope()) {
                    for (std::unique_ptr<Statement>& child : b.children()) {
                        if (child) {
                            localChildren.push_back(this->addStatement(child));
                        }
                    }
                }
                break;
            }
            case StatementKind::kVarDeclaration: {
                VarDeclaration& decl = stmt->as<VarDeclaration>();
                nodes[myId].has_value = decl.value() != nullptr;
                nodes[myId].is_const = decl.var()->modifierFlags().isConst();
                break;
            }
            default:
                break;
        }

        if (!localChildren.empty()) {
            nodes[myId].first_child = static_cast<uint32_t>(childIndices.size());
            nodes[myId].child_count = static_cast<uint32_t>(localChildren.size());
            childIndices.insert(childIndices.end(), localChildren.begin(), localChildren.end());
        }
        return myId;
    }
};

std::unique_ptr<Block> Transform::HoistSwitchVarDeclarationsAtTopLevel(
        const Context& context,
        StatementArray& cases,
        SymbolTable& switchSymbols,
        Position pos) {
    HoistTreeBuilder builder;
    std::vector<uint32_t> caseRoots;
    caseRoots.reserve(static_cast<size_t>(cases.size()));
    for (std::unique_ptr<Statement>& sc : cases) {
        caseRoots.push_back(builder.addStatement(sc));
    }

    std::vector<SkiaRsHoistVarAction> actions;
    skia_rs_sksl_transform_plan_hoist_switch_var_decls(
            builder.nodes.data(),
            builder.nodes.size(),
            builder.childIndices.data(),
            builder.childIndices.size(),
            caseRoots.data(),
            caseRoots.size(),
            copy_hoist_actions_cb,
            &actions);

    if (actions.empty()) {
        return nullptr;
    }

    std::unique_ptr<SymbolTable> blockSymbols = switchSymbols.insertNewParent();
    StatementArray blockStmts;
    blockStmts.reserve_exact(static_cast<int>(actions.size()) + 1);

    for (const SkiaRsHoistVarAction& action : actions) {
        std::unique_ptr<Statement>* innerDeclaration = builder.nodePtrs[action.node_id];
        VarDeclaration& decl = (*innerDeclaration)->as<VarDeclaration>();
        Variable* var = decl.var();

        std::unique_ptr<Statement> replacementStmt;
        if (action.replacement_kind == 1) {
            struct AssignmentHelper : public IRHelpers {
                using IRHelpers::IRHelpers;
                std::unique_ptr<Statement> makeAssignmentStmt(VarDeclaration& d) const {
                    return Assign(Ref(d.var()), std::move(d.value()));
                }
            };
            AssignmentHelper helper(context);
            replacementStmt = helper.makeAssignmentStmt(decl);
        } else {
            SkASSERT(!var->modifierFlags().isConst() ||
                     Analysis::IsConstantExpression(*decl.value()));
            replacementStmt = Nop::Make();
        }

        blockStmts.push_back(std::move(*innerDeclaration));
        *innerDeclaration = std::move(replacementStmt);
        switchSymbols.moveSymbolTo(blockSymbols.get(), var, context);
    }

    return Block::MakeBlock(
            pos, std::move(blockStmts), Block::Kind::kBracedScope, std::move(blockSymbols));
}

// ============================================================================
// 12. Transform::RenamePrivateSymbols
// ============================================================================

static bool symbol_table_has_name_cb(void* ctx, const uint8_t* ptr, size_t len) {
    const auto* table = static_cast<const SymbolTable*>(ctx);
    std::string_view name(reinterpret_cast<const char*>(ptr), len);
    return table->find(name) != nullptr;
}

static void strip_export_flag_rust(const FunctionDeclaration* funcDecl, SymbolTable* symbols) {
    Symbol* mutableSym = symbols->findMutable(funcDecl->name());
    while (mutableSym) {
        FunctionDeclaration* mutableDecl = &mutableSym->as<FunctionDeclaration>();
        int32_t stripped = skia_rs_sksl_transform_strip_export_flag(
                static_cast<int32_t>(mutableDecl->modifierFlags().value()));
        mutableDecl->setModifierFlags(ModifierFlags(static_cast<ModifierFlag>(stripped)));
        mutableSym = mutableDecl->mutableNextOverload();
    }
}

void Transform::RenamePrivateSymbols(Context& context,
                                     Module& module,
                                     ProgramUsage* usage,
                                     ProgramKind kind) {
    class SymbolRenamer : public ProgramWriter {
    public:
        SymbolRenamer(Context& ctx, ProgramUsage* u, SymbolTable* symbolBase, ProgramKind k)
                : fContext(ctx)
                , fUsage(u)
                , fSymbolTableStack({symbolBase})
                , fKind(k) {}

        static std::string FindShortNameForSymbol(const Symbol* sym,
                                                  const SymbolTable* symbolTable,
                                                  const std::string& namePrefix) {
            std::string_view orig = sym->name();
            std::string out;
            skia_rs_sksl_transform_find_short_name(
                    reinterpret_cast<const uint8_t*>(orig.data()),
                    orig.size(),
                    reinterpret_cast<const uint8_t*>(namePrefix.data()),
                    namePrefix.size(),
                    symbol_table_has_name_cb,
                    const_cast<SymbolTable*>(symbolTable),
                    copy_string_cb,
                    &out);
            return out;
        }

        void minifyVariableName(const Variable* var) {
            std::string_view name = var->name();
            if (!skia_rs_sksl_transform_should_minify_variable(
                        reinterpret_cast<const uint8_t*>(name.data()), name.size())) {
                return;
            }
            SymbolTable* symbols = fSymbolTableStack.back();
            Symbol* mutableSym = symbols->findMutable(name);
            SkASSERTF(mutableSym != nullptr,
                      "symbol table missing '%.*s'",
                      static_cast<int>(name.size()),
                      name.data());
            SkASSERTF(mutableSym == var,
                      "wrong symbol found for '%.*s'",
                      static_cast<int>(name.size()),
                      name.data());

            std::string shortName = FindShortNameForSymbol(var, symbols, "");
            SkASSERT(symbols->findMutable(shortName) == nullptr);

            const std::string* ownedName = symbols->takeOwnershipOfString(std::move(shortName));
            symbols->renameSymbol(fContext, mutableSym, *ownedName);
        }

        void minifyFunctionName(const FunctionDeclaration* funcDecl) {
            std::string namePrefix;
            skia_rs_sksl_transform_function_minify_prefix(
                    static_cast<int8_t>(fKind), copy_string_cb, &namePrefix);
            SymbolTable* symbols = fSymbolTableStack.back();
            std::string shortName = FindShortNameForSymbol(funcDecl, symbols, namePrefix);
            SkASSERT(symbols->findMutable(shortName) == nullptr);

            if (skia_rs_sksl_transform_should_apply_function_rename(
                        shortName.size(), funcDecl->name().size())) {
                Symbol* mutableSym = symbols->findMutable(funcDecl->name());
                const std::string* ownedName = symbols->takeOwnershipOfString(std::move(shortName));
                symbols->renameSymbol(fContext, mutableSym, *ownedName);
            }
        }

        void minifyFunction(FunctionDefinition& def) {
            const FunctionDeclaration* funcDecl = &def.declaration();
            std::string_view fnName = funcDecl->name();
            if (skia_rs_sksl_transform_function_name_can_be_minified(
                        static_cast<int8_t>(fKind),
                        funcDecl->isMain(),
                        reinterpret_cast<const uint8_t*>(fnName.data()),
                        fnName.size(),
                        static_cast<int32_t>(funcDecl->modifierFlags().value()))) {
                this->minifyFunctionName(funcDecl);
            }

            Analysis::SymbolTableStackBuilder symbolTableStackBuilder(
                    def.body().get(), &fSymbolTableStack);
            for (Variable* param : funcDecl->parameters()) {
                this->minifyVariableName(param);
            }
        }

        void minifyPrototype(FunctionPrototype& proto) {
            const FunctionDeclaration* funcDecl = &proto.declaration();
            if (funcDecl->definition()) {
                return;
            }
            for (Variable* param : funcDecl->parameters()) {
                param->setName("");
            }
        }

        bool visitProgramElement(ProgramElement& elem) override {
            switch (elem.kind()) {
                case ProgramElement::Kind::kFunction:
                    this->minifyFunction(elem.as<FunctionDefinition>());
                    return INHERITED::visitProgramElement(elem);

                case ProgramElement::Kind::kFunctionPrototype:
                    this->minifyPrototype(elem.as<FunctionPrototype>());
                    return INHERITED::visitProgramElement(elem);

                default:
                    return false;
            }
        }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            Analysis::SymbolTableStackBuilder symbolTableStackBuilder(
                    stmt.get(), &fSymbolTableStack);
            if (stmt->is<VarDeclaration>()) {
                this->minifyVariableName(stmt->as<VarDeclaration>().var());
            }
            return INHERITED::visitStatementPtr(stmt);
        }

        Context& fContext;
        ProgramUsage* fUsage;
        std::vector<SymbolTable*> fSymbolTableStack;
        ProgramKind fKind;
        using INHERITED = ProgramWriter;
    };

    SymbolRenamer renamer{context, usage, module.fSymbols.get(), kind};
    for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
        renamer.visitProgramElement(*pe);
    }

    for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
        if (pe->is<FunctionDefinition>()) {
            const FunctionDeclaration* funcDecl = &pe->as<FunctionDefinition>().declaration();
            if (funcDecl->modifierFlags().isExport()) {
                strip_export_flag_rust(funcDecl, module.fSymbols.get());
            }
        }
    }
}

// ============================================================================
// 13. Transform::ReplaceConstVarsWithLiterals
// ============================================================================

void Transform::ReplaceConstVarsWithLiterals(Module& module, ProgramUsage* usage) {
    class ConstVarReplacer : public ProgramWriter {
    public:
        explicit ConstVarReplacer(ProgramUsage* u) : fUsage(u) {}

        using ProgramWriter::visitProgramElement;

        bool visitExpressionPtr(std::unique_ptr<Expression>& expr) override {
            if (expr->is<VariableReference>()) {
                VariableReference& var = expr->as<VariableReference>();
                if (fCandidates.contains(var.variable())) {
                    if (const Expression* value = ConstantFolder::GetConstantValueOrNull(var)) {
                        fUsage->remove(expr.get());
                        expr = value->clone();
                        fUsage->add(expr.get());
                        return false;
                    }
                }
            }
            return INHERITED::visitExpressionPtr(expr);
        }

        ProgramUsage* fUsage;
        THashSet<const Variable*> fCandidates;
        using INHERITED = ProgramWriter;
    };

    ConstVarReplacer visitor{usage};
    for (const auto& [var, count] : usage->fVariableCounts) {
        bool eligibleBasic =
                count.fVarExists && count.fWrite == 1 && var->modifierFlags().isConst() &&
                var->initialValue() != nullptr;
        size_t initSize = 0;
        size_t varDescSize = 0;
        if (eligibleBasic) {
            initSize = ConstantFolder::GetConstantValueForVariable(*var->initialValue())
                               ->description()
                               .size();
            varDescSize = var->description().size();
        }
        if (skia_rs_sksl_transform_should_replace_const_var(
                    count.fVarExists,
                    count.fWrite,
                    count.fRead,
                    static_cast<int32_t>(var->modifierFlags().value()),
                    var->initialValue() != nullptr,
                    varDescSize,
                    var->name().size(),
                    initSize)) {
            visitor.fCandidates.add(var);
        }
    }

    if (!visitor.fCandidates.empty()) {
        for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
            if (pe->is<FunctionDefinition>()) {
                visitor.visitProgramElement(*pe);
            }
        }
    }
}

// ============================================================================
// 14. Transform::ReplaceSplatCastsWithSwizzles
// ============================================================================

void Transform::ReplaceSplatCastsWithSwizzles(const Context& context, Module& module) {
    class SwizzleWriter : public ProgramWriter {
    public:
        explicit SwizzleWriter(const Context& ctx) : fContext(ctx) {}

        bool visitExpressionPtr(std::unique_ptr<Expression>& expr) override {
            if (INHERITED::visitExpressionPtr(expr)) {
                return true;
            }
            if (expr->is<ConstructorSplat>()) {
                std::unique_ptr<Expression>& arg = expr->as<ConstructorSplat>().argument();
                SkiaRsSplatSwizzlePlan plan =
                        skia_rs_sksl_transform_plan_splat_cast_to_swizzle(
                                static_cast<int32_t>(expr->kind()),
                                static_cast<int32_t>(arg->kind()),
                                arg->type().isFloat(),
                                arg->type().highPrecision(),
                                expr->type().columns());
                if (plan.should_replace) {
                    ComponentArray components;
                    for (uint8_t i = 0; i < plan.count; ++i) {
                        components.push_back(plan.components[i]);
                    }
                    expr = Swizzle::MakeExact(fContext,
                                              expr->position(),
                                              std::move(arg),
                                              std::move(components));
                }
            }
            return false;
        }

        const Context& fContext;
        using INHERITED = ProgramWriter;
    };

    for (std::unique_ptr<ProgramElement>& pe : module.fElements) {
        if (pe->is<FunctionDefinition>()) {
            SwizzleWriter writer{context};
            writer.visitStatementPtr(pe->as<FunctionDefinition>().body());
        }
    }
}

// ============================================================================
// 15. Transform::RewriteIndexedSwizzle
// ============================================================================

std::unique_ptr<Expression> Transform::RewriteIndexedSwizzle(const Context& context,
                                                             const IndexExpression& indexExpr) {
    const int8_t* compsPtr = nullptr;
    size_t compsLen = 0;
    if (indexExpr.base()->is<Swizzle>()) {
        const ComponentArray& comps = indexExpr.base()->as<Swizzle>().components();
        compsPtr = comps.data();
        compsLen = static_cast<size_t>(comps.size());
    }

    SkiaRsIndexedSwizzlePlan plan = skia_rs_sksl_transform_plan_rewrite_indexed_swizzle(
            static_cast<int32_t>(indexExpr.base()->kind()), compsPtr, compsLen);
    if (!plan.valid) {
        return nullptr;
    }

    const Swizzle& swizzle = indexExpr.base()->as<Swizzle>();
    const Type& vecType =
            context.fTypes.fInt->toCompound(context, plan.vec_columns, /*rows=*/1);
    std::unique_ptr<Expression> vec = ConstructorCompound::MakeFromConstants(
            context, indexExpr.fPosition, vecType, plan.vec_array);

    std::unique_ptr<Expression> innerExpr = IndexExpression::Make(
            context, indexExpr.fPosition, std::move(vec), indexExpr.index()->clone());

    return IndexExpression::Make(
            context, indexExpr.fPosition, swizzle.base()->clone(), std::move(innerExpr));
}

// ============================================================================
// 17. DebugTracePriv (replaces src/sksl/tracing/SkSLDebugTracePriv.cpp)
// ============================================================================

std::string DebugTracePriv::getSlotComponentSuffix(int slotIndex) const {
    const SlotDebugInfo& slot = fSlotInfo[slotIndex];
    std::string out;
    skia_rs_sksl_trace_get_slot_component_suffix(
            slot.columns, slot.rows, slot.componentIndex, copy_string_cb, &out);
    return out;
}

double DebugTracePriv::interpretValueBits(int slotIndex, int32_t valueBits) const {
    SkASSERT(slotIndex >= 0);
    SkASSERT(static_cast<size_t>(slotIndex) < fSlotInfo.size());
    return skia_rs_sksl_trace_interpret_value_bits(
            static_cast<int8_t>(fSlotInfo[slotIndex].numberKind), valueBits);
}

std::string DebugTracePriv::slotValueToString(int slotIndex, double value) const {
    SkASSERT(slotIndex >= 0);
    SkASSERT(static_cast<size_t>(slotIndex) < fSlotInfo.size());
    std::string out;
    skia_rs_sksl_trace_slot_value_to_string(
            static_cast<int8_t>(fSlotInfo[slotIndex].numberKind), value, copy_string_cb, &out);
    return out;
}

std::string DebugTracePriv::getSlotValue(int slotIndex, int32_t valueBits) const {
    SkASSERT(slotIndex >= 0);
    SkASSERT(static_cast<size_t>(slotIndex) < fSlotInfo.size());
    std::string out;
    skia_rs_sksl_trace_get_slot_value(
            static_cast<int8_t>(fSlotInfo[slotIndex].numberKind),
            valueBits,
            copy_string_cb,
            &out);
    return out;
}

void DebugTracePriv::setTraceCoord(const SkIPoint& coord) {
    fTraceCoord = coord;
}

void DebugTracePriv::setSource(const std::string& source) {
    fSource.clear();
    skia_rs_sksl_trace_split_source_lines(
            reinterpret_cast<const uint8_t*>(source.data()),
            source.size(),
            push_line_cb,
            &fSource);
}

void DebugTracePriv::dump(SkWStream* o) const {
    std::vector<SkiaRsSlotDebugInfo> ffiSlots;
    ffiSlots.reserve(fSlotInfo.size());
    for (const SlotDebugInfo& s : fSlotInfo) {
        ffiSlots.push_back(SkiaRsSlotDebugInfo{
                reinterpret_cast<const uint8_t*>(s.name.data()),
                s.name.size(),
                s.columns,
                s.rows,
                s.componentIndex,
                static_cast<int8_t>(s.numberKind),
                s.groupIndex,
                s.line,
                s.fnReturnValue,
        });
    }

    std::vector<SkiaRsStringSlice> ffiFuncs;
    ffiFuncs.reserve(fFuncInfo.size());
    for (const FunctionDebugInfo& f : fFuncInfo) {
        ffiFuncs.push_back(SkiaRsStringSlice{
                reinterpret_cast<const uint8_t*>(f.name.data()),
                f.name.size(),
        });
    }

    skia_rs_sksl_trace_dump(ffiSlots.data(),
                            ffiSlots.size(),
                            ffiFuncs.data(),
                            ffiFuncs.size(),
                            fTraceInfo.data(),
                            fTraceInfo.size(),
                            write_stream_cb,
                            o);
}

// ============================================================================
// 18. Tracer (replaces src/sksl/tracing/SkSLTraceHook.cpp)
// ============================================================================

std::unique_ptr<Tracer> Tracer::Make(std::vector<TraceInfo>* traceInfo) {
    auto hook = std::make_unique<Tracer>();
    hook->fTraceInfo = traceInfo;
    return hook;
}

void Tracer::line(int lineNum) {
    fTraceInfo->push_back(
            skia_rs_sksl_trace_make_op(static_cast<int32_t>(TraceInfo::Op::kLine), lineNum, 0));
}

void Tracer::var(int slot, int32_t val) {
    fTraceInfo->push_back(
            skia_rs_sksl_trace_make_op(static_cast<int32_t>(TraceInfo::Op::kVar), slot, val));
}

void Tracer::enter(int fnIdx) {
    fTraceInfo->push_back(
            skia_rs_sksl_trace_make_op(static_cast<int32_t>(TraceInfo::Op::kEnter), fnIdx, 0));
}

void Tracer::exit(int fnIdx) {
    fTraceInfo->push_back(
            skia_rs_sksl_trace_make_op(static_cast<int32_t>(TraceInfo::Op::kExit), fnIdx, 0));
}

void Tracer::scope(int delta) {
    fTraceInfo->push_back(
            skia_rs_sksl_trace_make_op(static_cast<int32_t>(TraceInfo::Op::kScope), delta, 0));
}

}  // namespace SkSL
