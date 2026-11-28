/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.1 C++/Rust FFI bridge for core SkSL (`skia_sksl_core_sources` subset):
// Replaces 15 C++ files:
//   SkSLLexer.cpp, SkSLOperator.cpp, SkSLBuiltinTypes.cpp, SkSLModule.cpp,
//   SkSLModuleLoader.cpp, SkSLPosition.cpp, SkSLString.cpp, SkSLUtil.cpp,
//   SkSLOutputStream.cpp, SkSLPool.cpp, SkSLErrorReporter.cpp, SkSLContext.cpp,
//   SkSLMangler.cpp, SkSLSampleUsage.cpp, SkSLIntrinsicList.cpp
//
// Companion bridge files:
//   SkSLCore_ModuleData_rust.cpp  -> replaces SkSLModuleDataDefault.cpp
//   SkSLCore_TypeShared_rust.cpp  -> replaces src/core/SkSLTypeShared.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkMutex.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/sksl/SkSLVersion.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkSLTypeShared.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLGLSL.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLLexer.h"
#include "src/sksl/SkSLMangler.h"
#include "src/sksl/SkSLMemoryPool.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLModuleLoader.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPool.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/spirv.h"

#include <algorithm>
#include <array>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// ============================================================================
// Compile-time ABI & enum discriminant static_asserts (C++ <-> Rust FFI)
// ============================================================================

// 1. SkSL::Token::Kind (all 94 discriminants)
static_assert(static_cast<int>(SkSL::Token::Kind::TK_END_OF_FILE) == 0);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FLOAT_LITERAL) == 1);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INT_LITERAL) == 2);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BAD_OCTAL) == 3);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_TRUE_LITERAL) == 4);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FALSE_LITERAL) == 5);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IF) == 6);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_ELSE) == 7);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FOR) == 8);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_WHILE) == 9);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DO) == 10);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SWITCH) == 11);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_CASE) == 12);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DEFAULT) == 13);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BREAK) == 14);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_CONTINUE) == 15);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DISCARD) == 16);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RETURN) == 17);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IN) == 18);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_OUT) == 19);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INOUT) == 20);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_UNIFORM) == 21);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_CONST) == 22);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FLAT) == 23);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_NOPERSPECTIVE) == 24);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INLINE) == 25);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_NOINLINE) == 26);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PURE) == 27);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_READONLY) == 28);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_WRITEONLY) == 29);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BUFFER) == 30);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_STRUCT) == 31);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LAYOUT) == 32);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_HIGHP) == 33);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_MEDIUMP) == 34);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LOWP) == 35);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_ES3) == 36);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_EXPORT) == 37);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_WORKGROUP) == 38);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PIXELLOCAL) == 39);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RESERVED) == 40);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PRIVATE_IDENTIFIER) == 41);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IDENTIFIER) == 42);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DIRECTIVE) == 43);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LPAREN) == 44);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RPAREN) == 45);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LBRACE) == 46);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RBRACE) == 47);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LBRACKET) == 48);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RBRACKET) == 49);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DOT) == 50);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_COMMA) == 51);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PLUSPLUS) == 52);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_MINUSMINUS) == 53);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PLUS) == 54);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_MINUS) == 55);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_STAR) == 56);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SLASH) == 57);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PERCENT) == 58);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SHL) == 59);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SHR) == 60);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEOR) == 61);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEXOR) == 62);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEAND) == 63);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISENOT) == 64);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LOGICALOR) == 65);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LOGICALXOR) == 66);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LOGICALAND) == 67);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LOGICALNOT) == 68);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_QUESTION) == 69);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_COLON) == 70);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_EQ) == 71);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_EQEQ) == 72);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_NEQ) == 73);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_GT) == 74);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LT) == 75);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_GTEQ) == 76);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LTEQ) == 77);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PLUSEQ) == 78);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_MINUSEQ) == 79);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_STAREQ) == 80);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SLASHEQ) == 81);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PERCENTEQ) == 82);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SHLEQ) == 83);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SHREQ) == 84);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEOREQ) == 85);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEXOREQ) == 86);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEANDEQ) == 87);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SEMICOLON) == 88);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_WHITESPACE) == 89);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LINE_COMMENT) == 90);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BLOCK_COMMENT) == 91);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INVALID) == 92);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_NONE) == 93);

// 2. SkSL::OperatorKind (all 35 discriminants)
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

// 3. SkSL::OperatorPrecedence (all 18 discriminants)
static_assert(sizeof(SkSL::OperatorPrecedence) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kParentheses) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPostfix) == 2);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPrefix) == 3);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kMultiplicative) == 4);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kAdditive) == 5);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kShift) == 6);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kRelational) == 7);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kEquality) == 8);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseAnd) == 9);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseXor) == 10);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseOr) == 11);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalAnd) == 12);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalXor) == 13);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalOr) == 14);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kTernary) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kAssignment) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kSequence) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kStatement) == 18);

// 4. SkSL::IntrinsicKind
static_assert(sizeof(SkSL::IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_abs_IntrinsicKind) == 0);
static_assert(static_cast<int8_t>(SkSL::k_atomicAdd_IntrinsicKind) == 9);
static_assert(static_cast<int8_t>(SkSL::k_dFdx_IntrinsicKind) == 22);
static_assert(static_cast<int8_t>(SkSL::k_fma_IntrinsicKind) == 36);
static_assert(static_cast<int8_t>(SkSL::k_inverse_IntrinsicKind) == 45);
static_assert(static_cast<int8_t>(SkSL::k_mix_IntrinsicKind) == 58);
static_assert(static_cast<int8_t>(SkSL::k_sample_IntrinsicKind) == 76);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAdd_IntrinsicKind) == 87);
static_assert(static_cast<int8_t>(SkSL::k_subgroupShuffle_IntrinsicKind) == 97);
static_assert(static_cast<int8_t>(SkSL::k_subpassLoad_IntrinsicKind) == 98);
static_assert(static_cast<int8_t>(SkSL::k_workgroupBarrier_IntrinsicKind) == 115);
static_assert(static_cast<int8_t>(SkSL::k_workgroupUniformLoad_IntrinsicKind) == 116);

// 5. SkSL::SampleUsage::Kind
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kPassThrough) == 1);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kUniformMatrix) == 2);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kFragCoord) == 3);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kExplicit) == 4);

// 6. SkSL::ModuleType (all 11 discriminants)
static_assert(sizeof(SkSL::ModuleType) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::program) == 0);
static_assert(static_cast<int8_t>(SkSL::ModuleType::unknown) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_shared) == 2);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_compute) == 3);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_frag) == 4);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_gpu) == 5);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_public) == 6);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_rt_shader) == 7);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_vert) == 8);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_graphite_frag) == 9);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_graphite_vert) == 10);

// 7. SkSL::ProgramKind (all 13 discriminants)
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

// 8. SkSL::ProgramElementKind (all 7 discriminants)
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kExtension) == 0);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunction) == 1);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kFunctionPrototype) == 2);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kGlobalVar) == 3);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kInterfaceBlock) == 4);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kModifiers) == 5);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kStructDefinition) == 6);

// 9. SkSL::GLSLGeneration, SkSL::Version, ShaderCaps::AdvBlendEqInteraction
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k110) == 0);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k130) == 1);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k140) == 2);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k150) == 3);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k330) == 4);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k400) == 5);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k420) == 6);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k310es) == 7);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k320es) == 8);
static_assert(static_cast<int32_t>(SkSL::Version::k100) == 0);
static_assert(static_cast<int32_t>(SkSL::Version::k300) == 1);
static_assert(static_cast<int32_t>(SkSL::ShaderCaps::kNotSupported_AdvBlendEqInteraction) == 0);
static_assert(static_cast<int32_t>(SkSL::ShaderCaps::kAutomatic_AdvBlendEqInteraction) == 1);
static_assert(static_cast<int32_t>(SkSL::ShaderCaps::kGeneralEnable_AdvBlendEqInteraction) == 2);

// 10. SkSL::Type enums & SpvDim_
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

static_assert(static_cast<int32_t>(SpvDim2D) == 1);
static_assert(static_cast<int32_t>(SpvDimRect) == 4);
static_assert(static_cast<int32_t>(SpvDimSubpassData) == 6);
static_assert(kSkSLTypeCount == 41);

// ============================================================================
// Extern "C" FFI declarations matching `skia-rs-ffi/src/sksl_core.rs`
// ============================================================================

namespace {

struct FfiCoercionCost {
    int32_t normal_cost;
    int32_t narrowing_cost;
    bool impossible;
};
static_assert(sizeof(FfiCoercionCost) == sizeof(SkSL::CoercionCost));
static_assert(offsetof(FfiCoercionCost, normal_cost) == offsetof(SkSL::CoercionCost, fNormalCost));
static_assert(offsetof(FfiCoercionCost, narrowing_cost) ==
              offsetof(SkSL::CoercionCost, fNarrowingCost));
static_assert(offsetof(FfiCoercionCost, impossible) == offsetof(SkSL::CoercionCost, fImpossible));

struct FfiOperandTypeInfo {
    int32_t columns;
    int32_t rows;
    bool is_void;
    bool is_opaque;
    bool is_scalar;
    bool is_vector;
    bool is_matrix;
    bool component_is_boolean;
    bool component_is_integer;
};
static_assert(sizeof(FfiOperandTypeInfo) == 16);
static_assert(offsetof(FfiOperandTypeInfo, columns) == 0);
static_assert(offsetof(FfiOperandTypeInfo, rows) == 4);
static_assert(offsetof(FfiOperandTypeInfo, is_void) == 8);
static_assert(offsetof(FfiOperandTypeInfo, component_is_integer) == 14);

struct FfiBinaryTypeInputs {
    FfiOperandTypeInfo left;
    FfiOperandTypeInfo right;
    FfiCoercionCost right_to_left;
    FfiCoercionCost left_to_right;
    FfiCoercionCost left_to_bool;
    FfiCoercionCost right_to_bool;
    FfiCoercionCost right_comp_to_left_comp;
    FfiCoercionCost left_comp_to_right_comp;
    bool allow_narrowing;
};
static_assert(offsetof(FfiBinaryTypeInputs, left) == 0);
static_assert(offsetof(FfiBinaryTypeInputs, right) == 16);
static_assert(offsetof(FfiBinaryTypeInputs, right_to_left) == 32);

struct FfiBinaryTypeChoice {
    int32_t columns;
    int32_t rows;
    uint8_t kind;
};
static_assert(sizeof(FfiBinaryTypeChoice) == 12);
static_assert(offsetof(FfiBinaryTypeChoice, columns) == 0);
static_assert(offsetof(FfiBinaryTypeChoice, rows) == 4);
static_assert(offsetof(FfiBinaryTypeChoice, kind) == 8);

struct FfiBinaryTypeResult {
    FfiBinaryTypeChoice left;
    FfiBinaryTypeChoice right;
    FfiBinaryTypeChoice result;
};
static_assert(sizeof(FfiBinaryTypeResult) == 36);

struct FfiShaderCapsInit {
    bool shader_derivative_support;
    bool explicit_texture_lod_support;
    bool flat_interpolation_support;
    bool no_perspective_interpolation_support;
    bool sample_mask_support;
    bool external_texture_support;
};
static_assert(sizeof(FfiShaderCapsInit) == 6);

struct FfiBuiltinTypeSpec {
    const char* name;
    const char* abbrev;
    const uint8_t* generic_types;
    size_t generic_count;
    int32_t spv_dim;
    uint8_t id;
    uint8_t recipe_tag;
    int8_t number_kind;
    int8_t priority;
    int8_t bit_width;
    int8_t columns;
    int8_t rows;
    int8_t type_kind;
    int8_t texture_access;
    uint8_t ref_type_id;
    bool is_depth;
    bool is_arrayed;
    bool is_multisampled;
};
static_assert(offsetof(FfiBuiltinTypeSpec, name) == 0);
static_assert(offsetof(FfiBuiltinTypeSpec, abbrev) == sizeof(void*));
static_assert(offsetof(FfiBuiltinTypeSpec, generic_types) == 2 * sizeof(void*));
static_assert(offsetof(FfiBuiltinTypeSpec, generic_count) == 3 * sizeof(void*));

}  // namespace

extern "C" {

void skia_rs_sksl_lexer_next(const uint8_t* text,
                             size_t len,
                             int32_t* offset,
                             uint8_t* out_kind,
                             int32_t* out_offset,
                             int32_t* out_length);

uint8_t skia_rs_sksl_operator_binary_precedence(uint8_t kind);
const char* skia_rs_sksl_operator_name(uint8_t kind);
const uint8_t* skia_rs_sksl_operator_tight_name(uint8_t kind, size_t* out_len);
bool skia_rs_sksl_operator_is_assignment(uint8_t kind);
bool skia_rs_sksl_operator_is_compound_assignment(uint8_t kind);
uint8_t skia_rs_sksl_operator_remove_assignment(uint8_t kind);
bool skia_rs_sksl_operator_is_relational(uint8_t kind);
bool skia_rs_sksl_operator_is_only_valid_for_integral_types(uint8_t kind);
bool skia_rs_sksl_operator_is_valid_for_matrix_or_vector(uint8_t kind);
bool skia_rs_sksl_operator_is_matrix_multiply(uint8_t kind,
                                              bool left_is_matrix,
                                              bool left_is_vector,
                                              bool right_is_matrix,
                                              bool right_is_vector);
bool skia_rs_sksl_operator_determine_binary_type(uint8_t kind,
                                                 const FfiBinaryTypeInputs* inputs,
                                                 FfiBinaryTypeResult* out);

int32_t skia_rs_sksl_position_line(int32_t start_offset,
                                   const uint8_t* source,
                                   size_t source_len);

size_t skia_rs_sksl_f32_to_string(float value, uint8_t* buf, size_t cap);
size_t skia_rs_sksl_f64_to_string(double value, uint8_t* buf, size_t cap);
bool skia_rs_sksl_stod(const uint8_t* data, size_t len, float* out_value);
bool skia_rs_sksl_stoi(const uint8_t* data, size_t len, int64_t* out_value);

size_t skia_rs_sksl_mangler_unique_name(int32_t* counter,
                                        const uint8_t* base_name,
                                        size_t base_len,
                                        bool (*exists_cb)(void*, const uint8_t*, size_t),
                                        void* cb_ctx,
                                        uint8_t* out_buf,
                                        size_t out_cap);

void skia_rs_sksl_sample_usage_merge(int32_t a_kind,
                                     bool a_has_perspective,
                                     int32_t b_kind,
                                     bool b_has_perspective,
                                     int32_t* out_kind,
                                     bool* out_has_perspective);

int8_t skia_rs_sksl_find_intrinsic_kind(const uint8_t* name, size_t len);
size_t skia_rs_sksl_intrinsic_count();
bool skia_rs_sksl_intrinsic_entry(size_t index,
                                  const uint8_t** out_name,
                                  size_t* out_len,
                                  int8_t* out_kind);

void skia_rs_sksl_make_shader_caps(bool standalone_or_no_ganesh, FfiShaderCapsInit* out);
bool skia_rs_sksl_builtin_type_to_sksl_type(uint8_t builtin_id, int8_t* out_type);

bool skia_rs_sksl_should_report_error(const uint8_t* msg, size_t len);

size_t skia_rs_sksl_pool_get_tls();
bool skia_rs_sksl_pool_is_attached();
bool skia_rs_sksl_pool_attach(size_t handle);
bool skia_rs_sksl_pool_detach(size_t handle);
bool skia_rs_sksl_pool_on_destroy(size_t handle);
bool skia_rs_sksl_context_validate_lifecycle();

size_t skia_rs_sksl_builtin_type_count();
bool skia_rs_sksl_builtin_type_spec(size_t index, FfiBuiltinTypeSpec* out);
const uint8_t* skia_rs_sksl_root_types(size_t* out_len);
const uint8_t* skia_rs_sksl_private_types(size_t* out_len);
const uint8_t* skia_rs_sksl_public_type_aliases(size_t* out_len);

const char* skia_rs_sksl_module_type_to_string(int8_t module_type);
const char* skia_rs_sksl_module_filename(int8_t module_type);
int8_t skia_rs_sksl_module_program_kind(int8_t module_type);
uint8_t skia_rs_sksl_module_classify_element(int32_t element_kind);

}  // extern "C"

// ============================================================================
// 1. SkSL::Lexer (replaces SkSLLexer.cpp)
// ============================================================================

namespace SkSL {

Token Lexer::next() {
    uint8_t rawKind = 0;
    int32_t tokOffset = 0;
    int32_t tokLength = 0;
    skia_rs_sksl_lexer_next(reinterpret_cast<const uint8_t*>(fText.data()),
                            fText.size(),
                            &fOffset,
                            &rawKind,
                            &tokOffset,
                            &tokLength);
    return Token(static_cast<Token::Kind>(rawKind), tokOffset, tokLength);
}

// ============================================================================
// 2. SkSL::Operator (replaces SkSLOperator.cpp)
// ============================================================================

OperatorPrecedence Operator::getBinaryPrecedence() const {
    uint8_t p = skia_rs_sksl_operator_binary_precedence(static_cast<uint8_t>(this->kind()));
    if (p == 0) {
        SK_ABORT("unsupported binary operator");
    }
    return static_cast<OperatorPrecedence>(p);
}

const char* Operator::operatorName() const {
    const char* name = skia_rs_sksl_operator_name(static_cast<uint8_t>(this->kind()));
    if (!name) {
        SkUNREACHABLE;
    }
    return name;
}

std::string_view Operator::tightOperatorName() const {
    size_t len = 0;
    const uint8_t* ptr =
            skia_rs_sksl_operator_tight_name(static_cast<uint8_t>(this->kind()), &len);
    if (!ptr) {
        SkUNREACHABLE;
    }
    return std::string_view(reinterpret_cast<const char*>(ptr), len);
}

bool Operator::isAssignment() const {
    return skia_rs_sksl_operator_is_assignment(static_cast<uint8_t>(this->kind()));
}

bool Operator::isCompoundAssignment() const {
    return skia_rs_sksl_operator_is_compound_assignment(static_cast<uint8_t>(this->kind()));
}

Operator Operator::removeAssignment() const {
    return Operator(static_cast<Kind>(
            skia_rs_sksl_operator_remove_assignment(static_cast<uint8_t>(this->kind()))));
}

bool Operator::isRelational() const {
    return skia_rs_sksl_operator_is_relational(static_cast<uint8_t>(this->kind()));
}

bool Operator::isOnlyValidForIntegralTypes() const {
    return skia_rs_sksl_operator_is_only_valid_for_integral_types(
            static_cast<uint8_t>(this->kind()));
}

bool Operator::isValidForMatrixOrVector() const {
    return skia_rs_sksl_operator_is_valid_for_matrix_or_vector(
            static_cast<uint8_t>(this->kind()));
}

bool Operator::isMatrixMultiply(const Type& left, const Type& right) const {
    return skia_rs_sksl_operator_is_matrix_multiply(static_cast<uint8_t>(this->kind()),
                                                    left.isMatrix(),
                                                    left.isVector(),
                                                    right.isMatrix(),
                                                    right.isVector());
}

static FfiCoercionCost to_ffi_cost(CoercionCost c) {
    return FfiCoercionCost{c.fNormalCost, c.fNarrowingCost, c.fImpossible};
}

static FfiOperandTypeInfo to_ffi_operand(const Type& t) {
    const Type& comp = t.componentType();
    bool hasDims = t.isScalar() || t.isVector() || t.isMatrix();
    return FfiOperandTypeInfo{
            hasDims ? t.columns() : 0,
            hasDims ? t.rows() : 0,
            t.isVoid(),
            t.isOpaque(),
            t.isScalar(),
            t.isVector(),
            t.isMatrix(),
            comp.isBoolean(),
            comp.isInteger(),
    };
}

static const Type* resolve_binary_choice(const Context& context,
                                         const Type& left,
                                         const Type& right,
                                         const FfiBinaryTypeChoice& choice) {
    switch (choice.kind) {
        case 0: return &left;
        case 1: return &right;
        case 2: return context.fTypes.fBool.get();
        case 3: return &left.componentType();
        case 4: return &right.componentType();
        case 5: return &left.componentType().toCompound(context, choice.columns, choice.rows);
        case 6: return &right.componentType().toCompound(context, choice.columns, choice.rows);
        default: SkUNREACHABLE;
    }
}

bool Operator::determineBinaryType(const Context& context,
                                   const Type& left,
                                   const Type& right,
                                   const Type** outLeftType,
                                   const Type** outRightType,
                                   const Type** outResultType) const {
    const Type& leftComp = left.componentType();
    const Type& rightComp = right.componentType();
    FfiBinaryTypeInputs inputs{
            to_ffi_operand(left),
            to_ffi_operand(right),
            to_ffi_cost(right.coercionCost(left)),
            to_ffi_cost(left.coercionCost(right)),
            to_ffi_cost(left.coercionCost(*context.fTypes.fBool)),
            to_ffi_cost(right.coercionCost(*context.fTypes.fBool)),
            to_ffi_cost(rightComp.coercionCost(leftComp)),
            to_ffi_cost(leftComp.coercionCost(rightComp)),
            context.fConfig->fSettings.fAllowNarrowingConversions,
    };
    FfiBinaryTypeResult res{};
    if (!skia_rs_sksl_operator_determine_binary_type(
                static_cast<uint8_t>(this->kind()), &inputs, &res)) {
        return false;
    }
    *outLeftType = resolve_binary_choice(context, left, right, res.left);
    *outRightType = resolve_binary_choice(context, left, right, res.right);
    *outResultType = resolve_binary_choice(context, left, right, res.result);
    return true;
}

// ============================================================================
// 3. SkSL::Position (replaces SkSLPosition.cpp)
// ============================================================================

int Position::line(std::string_view source) const {
    SkASSERT(this->valid());
    if (fStartOffset == -1) {
        return -1;
    }
    if (!source.data()) {
        return -1;
    }
    SkASSERT(fStartOffset <= (int)source.length());
    return skia_rs_sksl_position_line(
            fStartOffset, reinterpret_cast<const uint8_t*>(source.data()), source.length());
}

// ============================================================================
// 4. SkSL::String / stod / stoi (replaces SkSLString.cpp)
// ============================================================================

bool stod(std::string_view s, SKSL_FLOAT* value) {
    return skia_rs_sksl_stod(
            reinterpret_cast<const uint8_t*>(s.data()), s.size(), value);
}

bool stoi(std::string_view s, SKSL_INT* value) {
    return skia_rs_sksl_stoi(
            reinterpret_cast<const uint8_t*>(s.data()), s.size(), value);
}

namespace String {

std::string printf(const char* fmt, ...) {
    va_list args;
    va_start(args, fmt);
    std::string result;
    vappendf(&result, fmt, args);
    va_end(args);
    return result;
}

void appendf(std::string* str, const char* fmt, ...) {
    va_list args;
    va_start(args, fmt);
    vappendf(str, fmt, args);
    va_end(args);
}

void vappendf(std::string* str, const char* fmt, va_list args) {
    constexpr size_t kBufferSize = 256;
    char buffer[kBufferSize];
    va_list reuse;
    va_copy(reuse, args);
    size_t size = vsnprintf(buffer, kBufferSize, fmt, args);
    if (kBufferSize >= size + 1) {
        str->append(buffer, size);
    } else {
        auto newBuffer = std::unique_ptr<char[]>(new char[size + 1]);
        vsnprintf(newBuffer.get(), size + 1, fmt, reuse);
        str->append(newBuffer.get(), size);
    }
    va_end(reuse);
}

}  // namespace String

// ============================================================================
// 5. SkSL::OutputStream (replaces SkSLOutputStream.cpp)
// ============================================================================

void OutputStream::writeString(const std::string& s) {
    this->write(s.c_str(), s.size());
}

void OutputStream::printf(const char format[], ...) {
    va_list args;
    va_start(args, format);
    this->appendVAList(format, args);
    va_end(args);
}

void OutputStream::appendVAList(const char format[], va_list args) {
    char buffer[kBufferSize];
    va_list copy;
    va_copy(copy, args);
    int length = vsnprintf(buffer, kBufferSize, format, args);
    if (length > (int)kBufferSize) {
        std::unique_ptr<char[]> bigBuffer(new char[length + 1]);
        vsnprintf(bigBuffer.get(), length + 1, format, copy);
        this->write(bigBuffer.get(), length);
    } else {
        this->write(buffer, length);
    }
    va_end(copy);
}

// ============================================================================
// 6. SkSL::Pool (replaces SkSLPool.cpp)
// ============================================================================

Pool::Pool() = default;

Pool::~Pool() {
    if (skia_rs_sksl_pool_on_destroy(reinterpret_cast<size_t>(fMemPool.get()))) {
        SkDEBUGFAIL("SkSL pool is being destroyed while it is still attached to the thread");
    }
}

std::unique_ptr<Pool> Pool::Create() {
    auto pool = std::unique_ptr<Pool>(new Pool);
    pool->fMemPool = MemoryPool::Make();
    return pool;
}

bool Pool::IsAttached() {
    return skia_rs_sksl_pool_is_attached();
}

void Pool::attachToThread() {
    bool ok = skia_rs_sksl_pool_attach(reinterpret_cast<size_t>(fMemPool.get()));
    SkASSERT(ok);
    (void)ok;
}

void Pool::detachFromThread() {
    bool ok = skia_rs_sksl_pool_detach(reinterpret_cast<size_t>(fMemPool.get()));
    SkASSERT(ok);
    (void)ok;
}

void* Pool::AllocMemory(size_t size) {
    auto* memPool = reinterpret_cast<MemoryPool*>(skia_rs_sksl_pool_get_tls());
    if (memPool) {
        return memPool->allocate(size);
    }
    return ::operator new(size);
}

void Pool::FreeMemory(void* ptr) {
    auto* memPool = reinterpret_cast<MemoryPool*>(skia_rs_sksl_pool_get_tls());
    if (memPool) {
        memPool->release(ptr);
        return;
    }
    ::operator delete(ptr);
}

// ============================================================================
// 7. SkSL::ErrorReporter (replaces SkSLErrorReporter.cpp)
// ============================================================================

void ErrorReporter::error(Position position, std::string_view msg) {
    if (!skia_rs_sksl_should_report_error(
                reinterpret_cast<const uint8_t*>(msg.data()), msg.size())) {
        return;
    }
    ++fErrorCount;
    this->handleError(msg, position);
}

void TestingOnly_AbortErrorReporter::handleError(std::string_view msg, Position pos) {
    SK_ABORT("%.*s", (int)msg.length(), msg.data());
}

// ============================================================================
// 8. SkSL::Context (replaces SkSLContext.cpp)
// ============================================================================

Context::Context(const BuiltinTypes& types, ErrorReporter& errors)
        : fTypes(types)
        , fErrors(&errors) {
    SkASSERT(skia_rs_sksl_context_validate_lifecycle());
}

Context::~Context() {
    SkASSERT(skia_rs_sksl_context_validate_lifecycle());
}

// ============================================================================
// 9. SkSL::Mangler (replaces SkSLMangler.cpp)
// ============================================================================

static bool mangler_symbol_exists_cb(void* ctx, const uint8_t* name, size_t len) {
    auto* symbolTable = static_cast<SymbolTable*>(ctx);
    return symbolTable->find(std::string_view(reinterpret_cast<const char*>(name), len)) != nullptr;
}

std::string Mangler::uniqueName(std::string_view baseName, SymbolTable* symbolTable) {
    SkASSERT(symbolTable);
    char outBuf[256];
    int32_t counter = fCounter;
    size_t len = skia_rs_sksl_mangler_unique_name(&counter,
                                                  reinterpret_cast<const uint8_t*>(baseName.data()),
                                                  baseName.size(),
                                                  &mangler_symbol_exists_cb,
                                                  symbolTable,
                                                  reinterpret_cast<uint8_t*>(outBuf),
                                                  sizeof(outBuf));
    fCounter = counter;
    return std::string(outBuf, std::min(len, sizeof(outBuf)));
}

// ============================================================================
// 10. SkSL::SampleUsage (replaces SkSLSampleUsage.cpp)
// ============================================================================

SampleUsage SampleUsage::merge(const SampleUsage& other) {
    SkASSERT(fKind != Kind::kUniformMatrix && other.fKind != Kind::kUniformMatrix);
    int32_t outKind = 0;
    bool outPersp = false;
    skia_rs_sksl_sample_usage_merge(static_cast<int32_t>(fKind),
                                    fHasPerspective,
                                    static_cast<int32_t>(other.fKind),
                                    other.fHasPerspective,
                                    &outKind,
                                    &outPersp);
    fKind = static_cast<Kind>(outKind);
    fHasPerspective = outPersp;
    return *this;
}

// ============================================================================
// 11. SkSL::IntrinsicList (replaces SkSLIntrinsicList.cpp)
// ============================================================================

const IntrinsicMap& GetIntrinsicMap() {
    static const SkNoDestructor<IntrinsicMap> kAllIntrinsics([] {
        IntrinsicMap map;
        size_t count = skia_rs_sksl_intrinsic_count();
        for (size_t i = 0; i < count; ++i) {
            const uint8_t* namePtr = nullptr;
            size_t nameLen = 0;
            int8_t kind = -1;
            if (skia_rs_sksl_intrinsic_entry(i, &namePtr, &nameLen, &kind)) {
                map.set(std::string_view(reinterpret_cast<const char*>(namePtr), nameLen),
                        static_cast<IntrinsicKind>(kind));
            }
        }
        return map;
    }());
    return *kAllIntrinsics;
}

IntrinsicKind FindIntrinsicKind(std::string_view functionName) {
    return static_cast<IntrinsicKind>(skia_rs_sksl_find_intrinsic_kind(
            reinterpret_cast<const uint8_t*>(functionName.data()), functionName.size()));
}

// ============================================================================
// 12. SkSL::BuiltinTypes (replaces SkSLBuiltinTypes.cpp)
// ============================================================================

static constexpr BuiltinTypePtr kAllBuiltinTypeMembers[112] = {
        &BuiltinTypes::fFloat,
        &BuiltinTypes::fFloat2,
        &BuiltinTypes::fFloat3,
        &BuiltinTypes::fFloat4,
        &BuiltinTypes::fHalf,
        &BuiltinTypes::fHalf2,
        &BuiltinTypes::fHalf3,
        &BuiltinTypes::fHalf4,
        &BuiltinTypes::fInt,
        &BuiltinTypes::fInt2,
        &BuiltinTypes::fInt3,
        &BuiltinTypes::fInt4,
        &BuiltinTypes::fUInt,
        &BuiltinTypes::fUInt2,
        &BuiltinTypes::fUInt3,
        &BuiltinTypes::fUInt4,
        &BuiltinTypes::fShort,
        &BuiltinTypes::fShort2,
        &BuiltinTypes::fShort3,
        &BuiltinTypes::fShort4,
        &BuiltinTypes::fUShort,
        &BuiltinTypes::fUShort2,
        &BuiltinTypes::fUShort3,
        &BuiltinTypes::fUShort4,
        &BuiltinTypes::fBool,
        &BuiltinTypes::fBool2,
        &BuiltinTypes::fBool3,
        &BuiltinTypes::fBool4,
        &BuiltinTypes::fInvalid,
        &BuiltinTypes::fPoison,
        &BuiltinTypes::fVoid,
        &BuiltinTypes::fFloatLiteral,
        &BuiltinTypes::fIntLiteral,
        &BuiltinTypes::fFloat2x2,
        &BuiltinTypes::fFloat2x3,
        &BuiltinTypes::fFloat2x4,
        &BuiltinTypes::fFloat3x2,
        &BuiltinTypes::fFloat3x3,
        &BuiltinTypes::fFloat3x4,
        &BuiltinTypes::fFloat4x2,
        &BuiltinTypes::fFloat4x3,
        &BuiltinTypes::fFloat4x4,
        &BuiltinTypes::fHalf2x2,
        &BuiltinTypes::fHalf2x3,
        &BuiltinTypes::fHalf2x4,
        &BuiltinTypes::fHalf3x2,
        &BuiltinTypes::fHalf3x3,
        &BuiltinTypes::fHalf3x4,
        &BuiltinTypes::fHalf4x2,
        &BuiltinTypes::fHalf4x3,
        &BuiltinTypes::fHalf4x4,
        &BuiltinTypes::fVec2,
        &BuiltinTypes::fVec3,
        &BuiltinTypes::fVec4,
        &BuiltinTypes::fIVec2,
        &BuiltinTypes::fIVec3,
        &BuiltinTypes::fIVec4,
        &BuiltinTypes::fUVec2,
        &BuiltinTypes::fUVec3,
        &BuiltinTypes::fUVec4,
        &BuiltinTypes::fBVec2,
        &BuiltinTypes::fBVec3,
        &BuiltinTypes::fBVec4,
        &BuiltinTypes::fMat2,
        &BuiltinTypes::fMat3,
        &BuiltinTypes::fMat4,
        &BuiltinTypes::fMat2x2,
        &BuiltinTypes::fMat2x3,
        &BuiltinTypes::fMat2x4,
        &BuiltinTypes::fMat3x2,
        &BuiltinTypes::fMat3x3,
        &BuiltinTypes::fMat3x4,
        &BuiltinTypes::fMat4x2,
        &BuiltinTypes::fMat4x3,
        &BuiltinTypes::fMat4x4,
        &BuiltinTypes::fTexture2D_sample,
        &BuiltinTypes::fTextureExternalOES,
        &BuiltinTypes::fTexture2DRect,
        &BuiltinTypes::fTexture2D,
        &BuiltinTypes::fReadOnlyTexture2D,
        &BuiltinTypes::fWriteOnlyTexture2D,
        &BuiltinTypes::fGenTexture2D,
        &BuiltinTypes::fReadableTexture2D,
        &BuiltinTypes::fWritableTexture2D,
        &BuiltinTypes::fSampler2D,
        &BuiltinTypes::fSamplerExternalOES,
        &BuiltinTypes::fSampler2DRect,
        &BuiltinTypes::fSampler,
        &BuiltinTypes::fSubpassInput,
        &BuiltinTypes::fSubpassInputMS,
        &BuiltinTypes::fGenType,
        &BuiltinTypes::fGenHType,
        &BuiltinTypes::fGenIType,
        &BuiltinTypes::fGenUType,
        &BuiltinTypes::fGenBType,
        &BuiltinTypes::fMat,
        &BuiltinTypes::fHMat,
        &BuiltinTypes::fSquareMat,
        &BuiltinTypes::fSquareHMat,
        &BuiltinTypes::fVec,
        &BuiltinTypes::fHVec,
        &BuiltinTypes::fIVec,
        &BuiltinTypes::fUVec,
        &BuiltinTypes::fSVec,
        &BuiltinTypes::fUSVec,
        &BuiltinTypes::fBVec,
        &BuiltinTypes::fSkCaps,
        &BuiltinTypes::fColorFilter,
        &BuiltinTypes::fShader,
        &BuiltinTypes::fBlender,
        &BuiltinTypes::fAtomicUInt,
        &BuiltinTypes::fAtomic_uint,
};

static Type* builtin_type_by_id(const BuiltinTypes& types, uint8_t id) {
    SkASSERT(id < std::size(kAllBuiltinTypeMembers));
    return (types.*(kAllBuiltinTypeMembers[id])).get();
}

static std::unique_ptr<Type> make_builtin_type_from_rust(uint8_t id, const BuiltinTypes& self) {
    FfiBuiltinTypeSpec spec{};
    bool ok = skia_rs_sksl_builtin_type_spec(id, &spec);
    SkASSERT(ok && spec.id == id);
    (void)ok;

    switch (spec.recipe_tag) {
        case 0:  // Scalar
            return Type::MakeScalarType(spec.name,
                                        spec.abbrev,
                                        static_cast<Type::NumberKind>(spec.number_kind),
                                        spec.priority,
                                        spec.bit_width);
        case 1:  // Vector
            return Type::MakeVectorType(
                    spec.name, spec.abbrev, *builtin_type_by_id(self, spec.ref_type_id), spec.columns);
        case 2:  // Matrix
            return Type::MakeMatrixType(spec.name,
                                        spec.abbrev,
                                        *builtin_type_by_id(self, spec.ref_type_id),
                                        spec.columns,
                                        spec.rows);
        case 3:  // Special
            return Type::MakeSpecialType(
                    spec.name, spec.abbrev, static_cast<Type::TypeKind>(spec.type_kind));
        case 4:  // Literal
            return Type::MakeLiteralType(
                    spec.name, *builtin_type_by_id(self, spec.ref_type_id), spec.priority);
        case 5:  // Alias
            return Type::MakeAliasType(spec.name, *builtin_type_by_id(self, spec.ref_type_id));
        case 6:  // Texture
            return Type::MakeTextureType(spec.name,
                                         static_cast<SpvDim_>(spec.spv_dim),
                                         spec.is_depth,
                                         spec.is_arrayed,
                                         spec.is_multisampled,
                                         static_cast<Type::TextureAccess>(spec.texture_access));
        case 7:  // Sampler
            return Type::MakeSamplerType(spec.name, *builtin_type_by_id(self, spec.ref_type_id));
        case 8: {  // Generic
            std::array<const Type*, 16> memberPtrs{};
            SkASSERT(spec.generic_count <= memberPtrs.size());
            for (size_t i = 0; i < spec.generic_count; ++i) {
                memberPtrs[i] = builtin_type_by_id(self, spec.generic_types[i]);
            }
            return Type::MakeGenericType(spec.name,
                                         SkSpan<const Type* const>(memberPtrs.data(),
                                                                   spec.generic_count),
                                         builtin_type_by_id(self, spec.ref_type_id));
        }
        case 9:  // Atomic
            return Type::MakeAtomicType(spec.name, spec.abbrev);
        default:
            SkUNREACHABLE;
    }
}

const BuiltinTypes& BuiltinTypes::Get() {
    static SkNoDestructor<BuiltinTypes> sBuiltinTypes;
    return *sBuiltinTypes;
}

BuiltinTypes::BuiltinTypes()
        : fFloat(make_builtin_type_from_rust(0, *this))
        , fFloat2(make_builtin_type_from_rust(1, *this))
        , fFloat3(make_builtin_type_from_rust(2, *this))
        , fFloat4(make_builtin_type_from_rust(3, *this))
        , fHalf(make_builtin_type_from_rust(4, *this))
        , fHalf2(make_builtin_type_from_rust(5, *this))
        , fHalf3(make_builtin_type_from_rust(6, *this))
        , fHalf4(make_builtin_type_from_rust(7, *this))
        , fInt(make_builtin_type_from_rust(8, *this))
        , fInt2(make_builtin_type_from_rust(9, *this))
        , fInt3(make_builtin_type_from_rust(10, *this))
        , fInt4(make_builtin_type_from_rust(11, *this))
        , fUInt(make_builtin_type_from_rust(12, *this))
        , fUInt2(make_builtin_type_from_rust(13, *this))
        , fUInt3(make_builtin_type_from_rust(14, *this))
        , fUInt4(make_builtin_type_from_rust(15, *this))
        , fShort(make_builtin_type_from_rust(16, *this))
        , fShort2(make_builtin_type_from_rust(17, *this))
        , fShort3(make_builtin_type_from_rust(18, *this))
        , fShort4(make_builtin_type_from_rust(19, *this))
        , fUShort(make_builtin_type_from_rust(20, *this))
        , fUShort2(make_builtin_type_from_rust(21, *this))
        , fUShort3(make_builtin_type_from_rust(22, *this))
        , fUShort4(make_builtin_type_from_rust(23, *this))
        , fBool(make_builtin_type_from_rust(24, *this))
        , fBool2(make_builtin_type_from_rust(25, *this))
        , fBool3(make_builtin_type_from_rust(26, *this))
        , fBool4(make_builtin_type_from_rust(27, *this))
        , fInvalid(make_builtin_type_from_rust(28, *this))
        , fPoison(make_builtin_type_from_rust(29, *this))
        , fVoid(make_builtin_type_from_rust(30, *this))
        , fFloatLiteral(make_builtin_type_from_rust(31, *this))
        , fIntLiteral(make_builtin_type_from_rust(32, *this))
        , fFloat2x2(make_builtin_type_from_rust(33, *this))
        , fFloat2x3(make_builtin_type_from_rust(34, *this))
        , fFloat2x4(make_builtin_type_from_rust(35, *this))
        , fFloat3x2(make_builtin_type_from_rust(36, *this))
        , fFloat3x3(make_builtin_type_from_rust(37, *this))
        , fFloat3x4(make_builtin_type_from_rust(38, *this))
        , fFloat4x2(make_builtin_type_from_rust(39, *this))
        , fFloat4x3(make_builtin_type_from_rust(40, *this))
        , fFloat4x4(make_builtin_type_from_rust(41, *this))
        , fHalf2x2(make_builtin_type_from_rust(42, *this))
        , fHalf2x3(make_builtin_type_from_rust(43, *this))
        , fHalf2x4(make_builtin_type_from_rust(44, *this))
        , fHalf3x2(make_builtin_type_from_rust(45, *this))
        , fHalf3x3(make_builtin_type_from_rust(46, *this))
        , fHalf3x4(make_builtin_type_from_rust(47, *this))
        , fHalf4x2(make_builtin_type_from_rust(48, *this))
        , fHalf4x3(make_builtin_type_from_rust(49, *this))
        , fHalf4x4(make_builtin_type_from_rust(50, *this))
        , fVec2(make_builtin_type_from_rust(51, *this))
        , fVec3(make_builtin_type_from_rust(52, *this))
        , fVec4(make_builtin_type_from_rust(53, *this))
        , fIVec2(make_builtin_type_from_rust(54, *this))
        , fIVec3(make_builtin_type_from_rust(55, *this))
        , fIVec4(make_builtin_type_from_rust(56, *this))
        , fUVec2(make_builtin_type_from_rust(57, *this))
        , fUVec3(make_builtin_type_from_rust(58, *this))
        , fUVec4(make_builtin_type_from_rust(59, *this))
        , fBVec2(make_builtin_type_from_rust(60, *this))
        , fBVec3(make_builtin_type_from_rust(61, *this))
        , fBVec4(make_builtin_type_from_rust(62, *this))
        , fMat2(make_builtin_type_from_rust(63, *this))
        , fMat3(make_builtin_type_from_rust(64, *this))
        , fMat4(make_builtin_type_from_rust(65, *this))
        , fMat2x2(make_builtin_type_from_rust(66, *this))
        , fMat2x3(make_builtin_type_from_rust(67, *this))
        , fMat2x4(make_builtin_type_from_rust(68, *this))
        , fMat3x2(make_builtin_type_from_rust(69, *this))
        , fMat3x3(make_builtin_type_from_rust(70, *this))
        , fMat3x4(make_builtin_type_from_rust(71, *this))
        , fMat4x2(make_builtin_type_from_rust(72, *this))
        , fMat4x3(make_builtin_type_from_rust(73, *this))
        , fMat4x4(make_builtin_type_from_rust(74, *this))
        , fTexture2D_sample(make_builtin_type_from_rust(75, *this))
        , fTextureExternalOES(make_builtin_type_from_rust(76, *this))
        , fTexture2DRect(make_builtin_type_from_rust(77, *this))
        , fTexture2D(make_builtin_type_from_rust(78, *this))
        , fReadOnlyTexture2D(make_builtin_type_from_rust(79, *this))
        , fWriteOnlyTexture2D(make_builtin_type_from_rust(80, *this))
        , fGenTexture2D(make_builtin_type_from_rust(81, *this))
        , fReadableTexture2D(make_builtin_type_from_rust(82, *this))
        , fWritableTexture2D(make_builtin_type_from_rust(83, *this))
        , fSampler2D(make_builtin_type_from_rust(84, *this))
        , fSamplerExternalOES(make_builtin_type_from_rust(85, *this))
        , fSampler2DRect(make_builtin_type_from_rust(86, *this))
        , fSampler(make_builtin_type_from_rust(87, *this))
        , fSubpassInput(make_builtin_type_from_rust(88, *this))
        , fSubpassInputMS(make_builtin_type_from_rust(89, *this))
        , fGenType(make_builtin_type_from_rust(90, *this))
        , fGenHType(make_builtin_type_from_rust(91, *this))
        , fGenIType(make_builtin_type_from_rust(92, *this))
        , fGenUType(make_builtin_type_from_rust(93, *this))
        , fGenBType(make_builtin_type_from_rust(94, *this))
        , fMat(make_builtin_type_from_rust(95, *this))
        , fHMat(make_builtin_type_from_rust(96, *this))
        , fSquareMat(make_builtin_type_from_rust(97, *this))
        , fSquareHMat(make_builtin_type_from_rust(98, *this))
        , fVec(make_builtin_type_from_rust(99, *this))
        , fHVec(make_builtin_type_from_rust(100, *this))
        , fIVec(make_builtin_type_from_rust(101, *this))
        , fUVec(make_builtin_type_from_rust(102, *this))
        , fSVec(make_builtin_type_from_rust(103, *this))
        , fUSVec(make_builtin_type_from_rust(104, *this))
        , fBVec(make_builtin_type_from_rust(105, *this))
        , fSkCaps(make_builtin_type_from_rust(106, *this))
        , fColorFilter(make_builtin_type_from_rust(107, *this))
        , fShader(make_builtin_type_from_rust(108, *this))
        , fBlender(make_builtin_type_from_rust(109, *this))
        , fAtomicUInt(make_builtin_type_from_rust(110, *this))
        , fAtomic_uint(make_builtin_type_from_rust(111, *this)) {
    SkASSERT(skia_rs_sksl_builtin_type_count() == std::size(kAllBuiltinTypeMembers));
}

// ============================================================================
// 13. SkSL::Util (replaces SkSLUtil.cpp)
// ============================================================================

std::unique_ptr<ShaderCaps> ShaderCapsFactory::MakeShaderCaps() {
#if defined(SKSL_STANDALONE) || !defined(SK_GANESH)
    constexpr bool kStandaloneOrNoGanesh = true;
#else
    constexpr bool kStandaloneOrNoGanesh = false;
#endif
    FfiShaderCapsInit init{};
    skia_rs_sksl_make_shader_caps(kStandaloneOrNoGanesh, &init);
    auto caps = std::make_unique<ShaderCaps>();
    caps->fShaderDerivativeSupport = init.shader_derivative_support;
    caps->fExplicitTextureLodSupport = init.explicit_texture_lod_support;
    caps->fFlatInterpolationSupport = init.flat_interpolation_support;
    caps->fNoPerspectiveInterpolationSupport = init.no_perspective_interpolation_support;
    caps->fSampleMaskSupport = init.sample_mask_support;
    caps->fExternalTextureSupport = init.external_texture_support;
    return caps;
}

void write_stringstream(const StringStream& s, OutputStream& out) {
    out.write(s.str().c_str(), s.str().size());
}

bool type_to_sksltype(const Context& context, const Type& type, SkSLType* outType) {
    static_assert(kSkSLTypeCount == 41);
    for (uint8_t id = 0; id < std::size(kAllBuiltinTypeMembers); ++id) {
        int8_t skslType = 0;
        if (skia_rs_sksl_builtin_type_to_sksl_type(id, &skslType)) {
            if (type.matches(*builtin_type_by_id(context.fTypes, id))) {
                *outType = static_cast<SkSLType>(skslType);
                return true;
            }
        }
    }
    return false;
}

// ============================================================================
// 14. SkSL::Module (replaces SkSLModule.cpp)
// ============================================================================

const char* ModuleTypeToString(ModuleType type) {
    return skia_rs_sksl_module_type_to_string(static_cast<int8_t>(type));
}

// ============================================================================
// 15. SkSL::ModuleLoader (replaces SkSLModuleLoader.cpp)
// ============================================================================

struct ModuleLoader::Impl {
    Impl();

    void makeRootSymbolTable();

    SkMutex fMutex;

    std::unique_ptr<const Module> fRootModule;

    std::unique_ptr<const Module> fSharedModule;
    std::unique_ptr<const Module> fGPUModule;
    std::unique_ptr<const Module> fVertexModule;
    std::unique_ptr<const Module> fFragmentModule;
    std::unique_ptr<const Module> fComputeModule;
    std::unique_ptr<const Module> fGraphiteVertexModule;
    std::unique_ptr<const Module> fGraphiteFragmentModule;

    std::unique_ptr<const Module> fPublicModule;
    std::unique_ptr<const Module> fRuntimeShaderModule;
};

ModuleLoader ModuleLoader::Get() {
    static SkNoDestructor<ModuleLoader::Impl> sModuleLoaderImpl;
    return ModuleLoader(*sModuleLoaderImpl);
}

ModuleLoader::ModuleLoader()
        : fLocalImpl(std::make_unique<Impl>())
        , fModuleLoader(*fLocalImpl) {
    fModuleLoader->fMutex.acquire();
}

ModuleLoader::ModuleLoader(ModuleLoader::Impl& m)
        : fLocalImpl(nullptr)
        , fModuleLoader(m) {
    fModuleLoader->fMutex.acquire();
}

ModuleLoader::~ModuleLoader() {
    fModuleLoader->fMutex.release();
}

ModuleLoader::Impl::Impl() {
    this->makeRootSymbolTable();
}

static std::unique_ptr<Module> compile_and_shrink(SkSL::Compiler* compiler,
                                                  ModuleType moduleType,
                                                  const Module* parent) {
    int8_t rawKind = skia_rs_sksl_module_program_kind(static_cast<int8_t>(moduleType));
    SkASSERT(rawKind >= 0);
    ProgramKind kind = static_cast<ProgramKind>(rawKind);
    const char* filename = skia_rs_sksl_module_filename(static_cast<int8_t>(moduleType));
    std::string moduleSource = GetModuleData(moduleType, filename);

    std::unique_ptr<Module> m = compiler->compileModule(kind,
                                                        moduleType,
                                                        std::move(moduleSource),
                                                        parent,
                                                        /*shouldInline=*/true);
    if (!m) {
        SK_ABORT("Unable to load module %s", ModuleTypeToString(moduleType));
    }

    m->fElements.erase(
            std::remove_if(m->fElements.begin(),
                           m->fElements.end(),
                           [](const std::unique_ptr<ProgramElement>& element) {
                               uint8_t action = skia_rs_sksl_module_classify_element(
                                       static_cast<int32_t>(element->kind()));
                               if (action == 0) {
                                   return false;  // Keep
                               }
                               if (action == 1) {
                                   return true;  // Remove FunctionPrototype
                               }
                               SkDEBUGFAILF("Unsupported element: %s\n",
                                            element->description().c_str());
                               return false;
                           }),
            m->fElements.end());

    m->fElements.shrink_to_fit();
    return m;
}

const Module* ModuleLoader::rootModule() {
    return fModuleLoader->fRootModule.get();
}

void ModuleLoader::addPublicTypeAliases(const SkSL::Module* module) {
    const SkSL::BuiltinTypes& types = BuiltinTypes::Get();
    SymbolTable* symbols = module->fSymbols.get();

    size_t aliasCount = 0;
    const uint8_t* aliasIds = skia_rs_sksl_public_type_aliases(&aliasCount);
    for (size_t i = 0; i < aliasCount; ++i) {
        symbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, aliasIds[i]));
    }

    size_t privCount = 0;
    const uint8_t* privIds = skia_rs_sksl_private_types(&privCount);
    for (size_t i = 0; i < privCount; ++i) {
        const Type* privType = builtin_type_by_id(types, privIds[i]);
        symbols->inject(Type::MakeAliasType(privType->name(), *types.fInvalid));
    }
}

const Module* ModuleLoader::loadPublicModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fPublicModule) {
        const Module* sharedModule = this->loadSharedModule(compiler);
        fModuleLoader->fPublicModule =
                compile_and_shrink(compiler, ModuleType::sksl_public, sharedModule);
        this->addPublicTypeAliases(fModuleLoader->fPublicModule.get());
    }
    return fModuleLoader->fPublicModule.get();
}

const Module* ModuleLoader::loadPrivateRTShaderModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fRuntimeShaderModule) {
        const Module* publicModule = this->loadPublicModule(compiler);
        fModuleLoader->fRuntimeShaderModule =
                compile_and_shrink(compiler, ModuleType::sksl_rt_shader, publicModule);
    }
    return fModuleLoader->fRuntimeShaderModule.get();
}

const Module* ModuleLoader::loadSharedModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fSharedModule) {
        const Module* rootModule = this->rootModule();
        fModuleLoader->fSharedModule =
                compile_and_shrink(compiler, ModuleType::sksl_shared, rootModule);
    }
    return fModuleLoader->fSharedModule.get();
}

const Module* ModuleLoader::loadGPUModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fGPUModule) {
        const Module* sharedModule = this->loadSharedModule(compiler);
        fModuleLoader->fGPUModule =
                compile_and_shrink(compiler, ModuleType::sksl_gpu, sharedModule);
    }
    return fModuleLoader->fGPUModule.get();
}

const Module* ModuleLoader::loadFragmentModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fFragmentModule) {
        const Module* gpuModule = this->loadGPUModule(compiler);
        fModuleLoader->fFragmentModule =
                compile_and_shrink(compiler, ModuleType::sksl_frag, gpuModule);
    }
    return fModuleLoader->fFragmentModule.get();
}

const Module* ModuleLoader::loadVertexModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fVertexModule) {
        const Module* gpuModule = this->loadGPUModule(compiler);
        fModuleLoader->fVertexModule =
                compile_and_shrink(compiler, ModuleType::sksl_vert, gpuModule);
    }
    return fModuleLoader->fVertexModule.get();
}

const Module* ModuleLoader::loadComputeModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fComputeModule) {
        const Module* gpuModule = this->loadGPUModule(compiler);
        fModuleLoader->fComputeModule =
                compile_and_shrink(compiler, ModuleType::sksl_compute, gpuModule);
    }
    return fModuleLoader->fComputeModule.get();
}

const Module* ModuleLoader::loadGraphiteFragmentModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fGraphiteFragmentModule) {
        const Module* fragmentModule = this->loadFragmentModule(compiler);
        fModuleLoader->fGraphiteFragmentModule =
                compile_and_shrink(compiler, ModuleType::sksl_graphite_frag, fragmentModule);
    }
    return fModuleLoader->fGraphiteFragmentModule.get();
}

const Module* ModuleLoader::loadGraphiteVertexModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fGraphiteVertexModule) {
        const Module* vertexModule = this->loadVertexModule(compiler);
        fModuleLoader->fGraphiteVertexModule =
                compile_and_shrink(compiler, ModuleType::sksl_graphite_vert, vertexModule);
    }
    return fModuleLoader->fGraphiteVertexModule.get();
}

void ModuleLoader::Impl::makeRootSymbolTable() {
    auto rootModule = std::make_unique<Module>();
    rootModule->fSymbols = std::make_unique<SymbolTable>(/*builtin=*/true);

    const BuiltinTypes& types = BuiltinTypes::Get();

    size_t rootCount = 0;
    const uint8_t* rootIds = skia_rs_sksl_root_types(&rootCount);
    for (size_t i = 0; i < rootCount; ++i) {
        rootModule->fSymbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, rootIds[i]));
    }

    size_t privCount = 0;
    const uint8_t* privIds = skia_rs_sksl_private_types(&privCount);
    for (size_t i = 0; i < privCount; ++i) {
        rootModule->fSymbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, privIds[i]));
    }

    rootModule->fSymbols->addOrDie(Variable::Make(/*pos=*/Position(),
                                                  /*modifiersPosition=*/Position(),
                                                  Layout{},
                                                  ModifierFlag::kNone,
                                                  types.fSkCaps.get(),
                                                  "sk_Caps",
                                                  /*mangledName=*/"",
                                                  /*builtin=*/false,
                                                  Variable::Storage::kGlobal));
    fRootModule = std::move(rootModule);
}

}  // namespace SkSL

// ============================================================================
// skstd::to_string(float|double) (replaces SkSLString.cpp)
// ============================================================================

namespace skstd {

std::string to_string(float value) {
    char buf[64];
    size_t len = skia_rs_sksl_f32_to_string(value, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    if (len <= sizeof(buf)) {
        return std::string(buf, len);
    }
    std::string out(len, '\0');
    skia_rs_sksl_f32_to_string(value, reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
}

std::string to_string(double value) {
    char buf[64];
    size_t len = skia_rs_sksl_f64_to_string(value, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    if (len <= sizeof(buf)) {
        return std::string(buf, len);
    }
    std::string out(len, '\0');
    skia_rs_sksl_f64_to_string(value, reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
}

}  // namespace skstd
