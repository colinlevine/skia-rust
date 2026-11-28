/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.4 C++/Rust FFI bridge (Part 4 of 4):
// Replaces src/sksl/SkSLParser.cpp.
// The complete recursive-descent SkSL parser — token stream, pushback buffer,
// speculative checkpoints, parse-depth enforcement, directives, layout qualifiers,
// modifier parsing, declarations, statements, all 15 expression precedence levels,
// literal parsing, and error diagnostics — executes in `#![forbid(unsafe_code)]`
// Rust crate `skia-rs-sksl-parser` (`parser.rs`).

#include "src/sksl/SkSLParser.h"

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/sksl/SkSLVersion.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLContinueStatement.h"
#include "src/sksl/ir/SkSLDiscardStatement.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLExtension.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLFunctionPrototype.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLPoison.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLTypeReference.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"

#include <algorithm>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

// ============================================================================
// Shared #[repr(C)] FFI structs (verified by compile-time static_asserts)
// ============================================================================

struct SkiaRsRawToken {
    int32_t kind;
    int32_t offset;
    int32_t length;
};

struct SkiaRsPosition {
    int32_t start_offset;
    int32_t end_offset;
};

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

struct SkiaRsModifiers {
    SkiaRsPosition pos;
    SkiaRsLayout layout;
    int32_t flags;
};

struct SkiaRsParsedField {
    SkiaRsPosition pos;
    SkiaRsLayout layout;
    int32_t modifier_flags;
    int32_t name_offset;
    int32_t name_len;
    uintptr_t type_handle;
};

struct SkiaRsForLoopPositions {
    SkiaRsPosition init_pos;
    SkiaRsPosition condition_pos;
    SkiaRsPosition next_pos;
};

struct SkiaRsTypeLookup {
    uintptr_t type_handle;
    int32_t status;
    bool is_interface_block;
    bool is_invalid_type;
    uint8_t pad[2];
};

// Enum discriminant parity static_asserts
static_assert(static_cast<int>(SkSL::Token::Kind::TK_END_OF_FILE) == 0);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FLOAT_LITERAL) == 1);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INT_LITERAL) == 2);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BAD_OCTAL) == 3);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_TRUE_LITERAL) == 4);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_FALSE_LITERAL) == 5);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IF) == 6);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RETURN) == 17);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IN) == 18);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_UNIFORM) == 21);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_CONST) == 22);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_STRUCT) == 31);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LAYOUT) == 32);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PIXELLOCAL) == 39);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_RESERVED) == 40);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PRIVATE_IDENTIFIER) == 41);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_IDENTIFIER) == 42);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DIRECTIVE) == 43);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LPAREN) == 44);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_DOT) == 50);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_PLUS) == 54);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_EQ) == 71);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BITWISEANDEQ) == 87);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_SEMICOLON) == 88);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_WHITESPACE) == 89);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_LINE_COMMENT) == 90);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_BLOCK_COMMENT) == 91);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_INVALID) == 92);
static_assert(static_cast<int>(SkSL::Token::Kind::TK_NONE) == 93);

static_assert(static_cast<int>(SkSL::Version::k100) == 0);
static_assert(static_cast<int>(SkSL::Version::k300) == 1);

static_assert(static_cast<int>(SkSL::VariableStorage::kGlobal) == 0);
static_assert(static_cast<int>(SkSL::VariableStorage::kInterfaceBlock) == 1);
static_assert(static_cast<int>(SkSL::VariableStorage::kLocal) == 2);
static_assert(static_cast<int>(SkSL::VariableStorage::kParameter) == 3);

static_assert(static_cast<int>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int>(SkSL::ModifierFlag::kFlat) == (1 << 0));
static_assert(static_cast<int>(SkSL::ModifierFlag::kNoPerspective) == (1 << 1));
static_assert(static_cast<int>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int>(SkSL::ModifierFlag::kHighp) == (1 << 6));
static_assert(static_cast<int>(SkSL::ModifierFlag::kMediump) == (1 << 7));
static_assert(static_cast<int>(SkSL::ModifierFlag::kLowp) == (1 << 8));
static_assert(static_cast<int>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int>(SkSL::ModifierFlag::kBuffer) == (1 << 11));
static_assert(static_cast<int>(SkSL::ModifierFlag::kPixelLocal) == (1 << 12));
static_assert(static_cast<int>(SkSL::ModifierFlag::kWorkgroup) == (1 << 13));
static_assert(static_cast<int>(SkSL::ModifierFlag::kExport) == (1 << 14));
static_assert(static_cast<int>(SkSL::ModifierFlag::kES3) == (1 << 15));
static_assert(static_cast<int>(SkSL::ModifierFlag::kPure) == (1 << 16));
static_assert(static_cast<int>(SkSL::ModifierFlag::kInline) == (1 << 17));
static_assert(static_cast<int>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

static_assert(static_cast<int>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int>(SkSL::LayoutFlag::kOriginUpperLeft) == (1 << 0));
static_assert(static_cast<int>(SkSL::LayoutFlag::kPushConstant) == (1 << 1));
static_assert(static_cast<int>(SkSL::LayoutFlag::kBlendSupportAllEquations) == (1 << 2));
static_assert(static_cast<int>(SkSL::LayoutFlag::kColor) == (1 << 3));
static_assert(static_cast<int>(SkSL::LayoutFlag::kLocation) == (1 << 4));
static_assert(static_cast<int>(SkSL::LayoutFlag::kOffset) == (1 << 5));
static_assert(static_cast<int>(SkSL::LayoutFlag::kBinding) == (1 << 6));
static_assert(static_cast<int>(SkSL::LayoutFlag::kTexture) == (1 << 7));
static_assert(static_cast<int>(SkSL::LayoutFlag::kSampler) == (1 << 8));
static_assert(static_cast<int>(SkSL::LayoutFlag::kIndex) == (1 << 9));
static_assert(static_cast<int>(SkSL::LayoutFlag::kSet) == (1 << 10));
static_assert(static_cast<int>(SkSL::LayoutFlag::kBuiltin) == (1 << 11));
static_assert(static_cast<int>(SkSL::LayoutFlag::kInputAttachmentIndex) == (1 << 12));
static_assert(static_cast<int>(SkSL::LayoutFlag::kVulkan) == (1 << 13));
static_assert(static_cast<int>(SkSL::LayoutFlag::kMetal) == (1 << 14));
static_assert(static_cast<int>(SkSL::LayoutFlag::kWebGPU) == (1 << 15));
static_assert(static_cast<int>(SkSL::LayoutFlag::kDirect3D) == (1 << 16));
static_assert(static_cast<int>(SkSL::LayoutFlag::kRGBA8) == (1 << 17));
static_assert(static_cast<int>(SkSL::LayoutFlag::kRGBA32F) == (1 << 18));
static_assert(static_cast<int>(SkSL::LayoutFlag::kR32F) == (1 << 19));
static_assert(static_cast<int>(SkSL::LayoutFlag::kLocalSizeX) == (1 << 20));
static_assert(static_cast<int>(SkSL::LayoutFlag::kLocalSizeY) == (1 << 21));
static_assert(static_cast<int>(SkSL::LayoutFlag::kLocalSizeZ) == (1 << 22));

static_assert(SkSL::Position::kMaxOffset == 0x7FFFFF);

// Struct layout static_asserts
static_assert(sizeof(SkiaRsRawToken) == 12);
static_assert(offsetof(SkiaRsRawToken, kind) == 0);
static_assert(offsetof(SkiaRsRawToken, offset) == 4);
static_assert(offsetof(SkiaRsRawToken, length) == 8);

static_assert(sizeof(SkiaRsPosition) == 8);
static_assert(offsetof(SkiaRsPosition, start_offset) == 0);
static_assert(offsetof(SkiaRsPosition, end_offset) == 4);

static_assert(sizeof(SkiaRsLayout) == 52);
static_assert(offsetof(SkiaRsLayout, flags) == 0);
static_assert(offsetof(SkiaRsLayout, local_size_z) == 48);

static_assert(sizeof(SkiaRsModifiers) == 64);
static_assert(offsetof(SkiaRsModifiers, pos) == 0);
static_assert(offsetof(SkiaRsModifiers, layout) == 8);
static_assert(offsetof(SkiaRsModifiers, flags) == 60);

static_assert(sizeof(SkiaRsParsedField) == 72 + sizeof(uintptr_t));
static_assert(offsetof(SkiaRsParsedField, pos) == 0);
static_assert(offsetof(SkiaRsParsedField, layout) == 8);
static_assert(offsetof(SkiaRsParsedField, modifier_flags) == 60);
static_assert(offsetof(SkiaRsParsedField, name_offset) == 64);
static_assert(offsetof(SkiaRsParsedField, name_len) == 68);
static_assert(offsetof(SkiaRsParsedField, type_handle) == 72);

static_assert(sizeof(SkiaRsForLoopPositions) == 24);
static_assert(offsetof(SkiaRsForLoopPositions, init_pos) == 0);
static_assert(offsetof(SkiaRsForLoopPositions, condition_pos) == 8);
static_assert(offsetof(SkiaRsForLoopPositions, next_pos) == 16);

static_assert(sizeof(SkiaRsTypeLookup) == sizeof(uintptr_t) + 8);
static_assert(offsetof(SkiaRsTypeLookup, type_handle) == 0);
static_assert(offsetof(SkiaRsTypeLookup, status) == sizeof(uintptr_t));
static_assert(offsetof(SkiaRsTypeLookup, is_interface_block) == sizeof(uintptr_t) + 4);
static_assert(offsetof(SkiaRsTypeLookup, is_invalid_type) == sizeof(uintptr_t) + 5);

struct SkiaRsParserHostVTable {
    SkiaRsRawToken (*lexer_next)(void* ctx);
    int32_t (*lexer_checkpoint)(void* ctx);
    void (*lexer_rewind)(void* ctx, int32_t offset);

    void (*report_error)(void* ctx, SkiaRsPosition pos, const uint8_t* msg_ptr, size_t msg_len);

    size_t (*push_checkpoint)(void* ctx);
    void (*accept_checkpoint)(void* ctx, size_t id);
    void (*rewind_checkpoint)(void* ctx, size_t id);

    void (*set_required_sksl_version)(void* ctx, int32_t version);

    bool (*is_builtin_type)(void* ctx, const uint8_t* name_ptr, size_t name_len);
    bool (*is_type)(void* ctx, const uint8_t* name_ptr, size_t name_len);
    SkiaRsTypeLookup (*resolve_type)(void* ctx,
                                     SkiaRsPosition pos,
                                     SkiaRsPosition qualifier_range,
                                     SkiaRsModifiers* modifiers,
                                     const uint8_t* name_ptr,
                                     size_t name_len);
    uintptr_t (*invalid_type)(void* ctx);
    uintptr_t (*poison_type)(void* ctx);

    uintptr_t (*array_type)(void* ctx, uintptr_t base, int32_t count, SkiaRsPosition pos);
    uintptr_t (*unsized_array_type)(void* ctx, uintptr_t base, SkiaRsPosition pos);

    uintptr_t (*push_symbol_table)(void* ctx);
    void (*pop_symbol_table)(void* ctx);
    void (*free_symbol_table)(void* ctx, uintptr_t symtab);
    void (*add_decl_params_to_symbol_table)(void* ctx, uintptr_t decl, uintptr_t symtab);

    void (*add_extension)(void* ctx,
                          SkiaRsPosition pos,
                          const uint8_t* name_ptr,
                          size_t name_len,
                          const uint8_t* behavior_ptr,
                          size_t behavior_len);
    bool (*add_modifiers_declaration)(void* ctx, const SkiaRsModifiers* mods);
    uintptr_t (*convert_function_declaration)(void* ctx,
                                              SkiaRsPosition pos,
                                              const SkiaRsModifiers* mods,
                                              const uint8_t* name_ptr,
                                              size_t name_len,
                                              const uintptr_t* params_ptr,
                                              size_t params_len,
                                              SkiaRsPosition start_pos,
                                              uintptr_t return_type);
    bool (*add_function_prototype)(void* ctx, uintptr_t decl);
    bool (*define_function)(void* ctx, SkiaRsPosition pos, uintptr_t decl, uintptr_t body);

    void (*add_global_var_declaration)(void* ctx,
                                       SkiaRsPosition pos,
                                       const SkiaRsModifiers* mods,
                                       uintptr_t var_type,
                                       SkiaRsPosition name_pos,
                                       const uint8_t* name_ptr,
                                       size_t name_len,
                                       uintptr_t initializer);
    uintptr_t (*convert_local_var_declaration)(void* ctx,
                                               SkiaRsPosition pos,
                                               const SkiaRsModifiers* mods,
                                               uintptr_t var_type,
                                               SkiaRsPosition name_pos,
                                               const uint8_t* name_ptr,
                                               size_t name_len,
                                               uintptr_t initializer);
    uintptr_t (*make_compound_statement)(void* ctx, uintptr_t existing, uintptr_t additional);

    uintptr_t (*convert_struct_definition)(void* ctx,
                                           SkiaRsPosition pos,
                                           const uint8_t* name_ptr,
                                           size_t name_len,
                                           const SkiaRsParsedField* fields_ptr,
                                           size_t fields_len);
    uintptr_t (*convert_parameter)(void* ctx,
                                   SkiaRsPosition pos,
                                   const SkiaRsModifiers* mods,
                                   uintptr_t param_type,
                                   SkiaRsPosition name_pos,
                                   const uint8_t* name_ptr,
                                   size_t name_len,
                                   int8_t storage);
    bool (*convert_interface_block)(void* ctx,
                                    SkiaRsPosition pos,
                                    const SkiaRsModifiers* mods,
                                    const uint8_t* type_name_ptr,
                                    size_t type_name_len,
                                    const SkiaRsParsedField* fields_ptr,
                                    size_t fields_len,
                                    const uint8_t* instance_name_ptr,
                                    size_t instance_name_len,
                                    int64_t array_size);

    uintptr_t (*make_nop)(void* ctx);
    uintptr_t (*statement_or_nop)(void* ctx, SkiaRsPosition pos, uintptr_t stmt);
    uintptr_t (*make_block)(void* ctx,
                            SkiaRsPosition pos,
                            const uintptr_t* stmts_ptr,
                            size_t stmts_len,
                            int32_t block_kind,
                            uintptr_t symtab,
                            bool force_real_block);
    uintptr_t (*convert_if)(void* ctx,
                            SkiaRsPosition pos,
                            uintptr_t test,
                            uintptr_t if_true,
                            uintptr_t if_false);
    uintptr_t (*convert_do)(void* ctx, SkiaRsPosition pos, uintptr_t body, uintptr_t test);
    uintptr_t (*convert_while)(void* ctx, SkiaRsPosition pos, uintptr_t test, uintptr_t body);
    uintptr_t (*convert_for)(void* ctx,
                             SkiaRsPosition pos,
                             SkiaRsForLoopPositions loop_positions,
                             uintptr_t initializer,
                             uintptr_t test,
                             uintptr_t next,
                             uintptr_t body,
                             uintptr_t symtab);
    uintptr_t (*convert_switch)(void* ctx,
                                SkiaRsPosition pos,
                                uintptr_t value,
                                const uintptr_t* case_values_ptr,
                                const uintptr_t* case_blocks_ptr,
                                size_t case_count,
                                uintptr_t symtab);
    uintptr_t (*make_return)(void* ctx, SkiaRsPosition pos, uintptr_t expr);
    uintptr_t (*make_break)(void* ctx, SkiaRsPosition pos);
    uintptr_t (*make_continue)(void* ctx, SkiaRsPosition pos);
    uintptr_t (*convert_discard)(void* ctx, SkiaRsPosition pos);
    uintptr_t (*convert_expression_statement)(void* ctx, uintptr_t expr);

    uintptr_t (*make_poison)(void* ctx, SkiaRsPosition pos);
    uintptr_t (*expr_or_poison)(void* ctx, SkiaRsPosition pos, uintptr_t expr);
    SkiaRsPosition (*expr_position)(void* ctx, uintptr_t expr);
    void (*set_expr_position)(void* ctx, uintptr_t expr, SkiaRsPosition pos);
    bool (*expr_is_poison)(void* ctx, uintptr_t expr);
    bool (*expr_get_constant_int)(void* ctx, uintptr_t expr, int64_t* out);

    uintptr_t (*instantiate_symbol_ref)(void* ctx,
                                        const uint8_t* name_ptr,
                                        size_t name_len,
                                        SkiaRsPosition pos);
    uintptr_t (*make_int_literal)(void* ctx, SkiaRsPosition pos, int64_t val);
    uintptr_t (*make_float_literal)(void* ctx, SkiaRsPosition pos, float val);
    uintptr_t (*make_bool_literal)(void* ctx, SkiaRsPosition pos, bool val);
    uintptr_t (*convert_binary)(void* ctx,
                                SkiaRsPosition pos,
                                uintptr_t left,
                                uint8_t op,
                                uintptr_t right);
    uintptr_t (*convert_ternary)(void* ctx,
                                 SkiaRsPosition pos,
                                 uintptr_t test,
                                 uintptr_t if_true,
                                 uintptr_t if_false);
    uintptr_t (*convert_prefix)(void* ctx, SkiaRsPosition pos, uint8_t op, uintptr_t operand);
    uintptr_t (*convert_postfix)(void* ctx, SkiaRsPosition pos, uintptr_t operand, uint8_t op);
    uintptr_t (*convert_index)(void* ctx, SkiaRsPosition pos, uintptr_t base, uintptr_t index);
    uintptr_t (*convert_swizzle_or_field)(void* ctx,
                                          SkiaRsPosition pos,
                                          uintptr_t base,
                                          const uint8_t* mask_ptr,
                                          size_t mask_len,
                                          SkiaRsPosition mask_pos);
    uintptr_t (*convert_call)(void* ctx,
                              SkiaRsPosition pos,
                              uintptr_t base,
                              const uintptr_t* args_ptr,
                              size_t args_len);

    void (*free_expr)(void* ctx, uintptr_t expr);
    void (*free_stmt)(void* ctx, uintptr_t stmt);
    void (*free_var)(void* ctx, uintptr_t var);
};

extern "C" {

void skia_rs_sksl_parser_parse_declarations(const uint8_t* src_ptr,
                                            size_t src_len,
                                            int8_t program_kind,
                                            const SkiaRsParserHostVTable* vtable,
                                            void* ctx,
                                            bool* out_fatal);

bool skia_rs_sksl_parser_is_whitespace_token(int32_t kind);
int32_t skia_rs_sksl_parser_parse_modifier_token(int32_t kind);
bool skia_rs_sksl_parser_lookup_layout_qualifier(const uint8_t* name_ptr,
                                                 size_t name_len,
                                                 int32_t* out_flag,
                                                 bool* out_takes_int);
void skia_rs_sksl_parser_apply_layout_int(SkiaRsLayout* layout, int32_t flag, int32_t value);
bool skia_rs_sksl_parser_parse_int(const uint8_t* ptr, size_t len, int64_t* out);
bool skia_rs_sksl_parser_parse_float(const uint8_t* ptr, size_t len, float* out);
SkiaRsPosition skia_rs_sksl_parser_range_of_at_least_one_char(int32_t start, int32_t end);
bool skia_rs_sksl_parser_assignment_op_for_token(int32_t kind, uint8_t* out_op);
bool skia_rs_sksl_parser_unary_op_for_token(int32_t kind, uint8_t* out_op);

}  // extern "C"

inline SkSL::Position to_cpp_pos(SkiaRsPosition p) {
    if (p.start_offset == -1) {
        return SkSL::Position();
    }
    return SkSL::Position::Range(p.start_offset, p.end_offset);
}

inline SkiaRsPosition to_rs_pos(SkSL::Position p) {
    if (!p.valid()) {
        return SkiaRsPosition{-1, -1};
    }
    return SkiaRsPosition{p.startOffset(), p.endOffset()};
}

inline SkSL::Layout to_cpp_layout(const SkiaRsLayout& l) {
    SkSL::Layout out;
    out.fFlags = SkSL::LayoutFlags(static_cast<SkSL::LayoutFlag>(l.flags));
    out.fLocation = l.location;
    out.fOffset = l.offset;
    out.fBinding = l.binding;
    out.fTexture = l.texture;
    out.fSampler = l.sampler;
    out.fIndex = l.index;
    out.fSet = l.set;
    out.fBuiltin = l.builtin;
    out.fInputAttachmentIndex = l.input_attachment_index;
    out.fLocalSizeX = l.local_size_x;
    out.fLocalSizeY = l.local_size_y;
    out.fLocalSizeZ = l.local_size_z;
    return out;
}

inline SkSL::Modifiers to_cpp_modifiers(const SkiaRsModifiers& m) {
    return SkSL::Modifiers{
            to_cpp_pos(m.pos),
            to_cpp_layout(m.layout),
            SkSL::ModifierFlags(static_cast<SkSL::ModifierFlag>(m.flags)),
    };
}

inline std::string_view sv_from_raw(const uint8_t* ptr, size_t len) {
    if (!ptr || len == 0) {
        return std::string_view();
    }
    return std::string_view(reinterpret_cast<const char*>(ptr), len);
}

static constexpr int kMaxParseDepth = 50;

}  // namespace

namespace SkSL {

class Parser::AutoDepth {
public:
    AutoDepth(Parser* p) : fParser(p), fDepth(0) {}

    ~AutoDepth() {
        fParser->fDepth -= fDepth;
    }

    bool increase() {
        ++fDepth;
        ++fParser->fDepth;
        if (fParser->fDepth > kMaxParseDepth) {
            fParser->error(fParser->peek(), "exceeded max parse depth");
            fParser->fEncounteredFatalError = true;
            return false;
        }
        return true;
    }

private:
    raw_ptr<Parser> fParser;
    int fDepth;
};

class Parser::AutoSymbolTable {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    AutoSymbolTable(Parser* p, std::unique_ptr<SymbolTable>* newSymbolTable, bool enable = true) {
        if (enable) {
            fParser = p;
            raw_ptr<SymbolTable>& ctxSymbols = this->contextSymbolTable();
            *newSymbolTable = std::make_unique<SymbolTable>(ctxSymbols, ctxSymbols->isBuiltin());
            ctxSymbols = newSymbolTable->get();
        }
    }

    ~AutoSymbolTable() {
        if (fParser) {
            raw_ptr<SymbolTable>& ctxSymbols = this->contextSymbolTable();
            ctxSymbols = ctxSymbols->fParent.get();
        }
    }

private:
    raw_ptr<SymbolTable>& contextSymbolTable() {
        return fParser->fCompiler.context().fSymbolTable;
    }

    Parser* fParser = nullptr;
};

class Parser::Checkpoint {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    Checkpoint(Parser* p) : fParser(p) {
        Context& context = fParser->fCompiler.context();
        fPushbackCheckpoint = fParser->fPushback;
        fLexerCheckpoint = fParser->fLexer.getCheckpoint();
        fOldErrorReporter = context.fErrors;
        fOldEncounteredFatalError = fParser->fEncounteredFatalError;
        SkASSERT(fOldErrorReporter);
        context.setErrorReporter(&fErrorReporter);
    }

    ~Checkpoint() {
        SkASSERTF(!fOldErrorReporter, "Checkpoint was not accepted or rewound before destruction");
    }

    void accept() {
        this->restoreErrorReporter();
        fErrorReporter.forwardErrors(fParser);
    }

    void rewind() {
        this->restoreErrorReporter();
        fParser->fPushback = fPushbackCheckpoint;
        fParser->fLexer.rewindToCheckpoint(fLexerCheckpoint);
        fParser->fEncounteredFatalError = fOldEncounteredFatalError;
    }

private:
    class ForwardingErrorReporter : public ErrorReporter {
    public:
        void handleError(std::string_view msg, Position pos) override {
            fErrors.push_back({std::string(msg), pos});
        }

        void forwardErrors(Parser* parser) {
            for (const Error& error : fErrors) {
                parser->error(error.fPos, error.fMsg);
            }
        }

    private:
        struct Error {
            std::string fMsg;
            Position fPos;
        };

        skia_private::TArray<Error> fErrors;
    };

    void restoreErrorReporter() {
        SkASSERT(fOldErrorReporter);
        fParser->fCompiler.context().setErrorReporter(fOldErrorReporter);
        fOldErrorReporter = nullptr;
    }

    Parser* fParser;
    Token fPushbackCheckpoint;
    SkSL::Lexer::Checkpoint fLexerCheckpoint;
    ForwardingErrorReporter fErrorReporter;
    ErrorReporter* fOldErrorReporter;
    bool fOldEncounteredFatalError;
};

// ============================================================================
// Rust ParserEngine Host Bridge (used by Parser::declarations())
// ============================================================================

namespace {

class ForwardingCheckpointReporter : public ErrorReporter {
public:
    void handleError(std::string_view msg, Position pos) override {
        fErrors.push_back({std::string(msg), pos});
    }

    void forwardErrors(ErrorReporter* target) {
        for (const auto& e : fErrors) {
            target->error(e.pos, e.msg);
        }
    }

private:
    struct Entry {
        std::string msg;
        Position pos;
    };
    std::vector<Entry> fErrors;
};

struct HostCheckpoint {
    std::unique_ptr<ForwardingCheckpointReporter> reporter;
    ErrorReporter* oldReporter = nullptr;
};

struct ParserHostCtx {
    Compiler* compiler;
    Lexer* lexer;
    const std::string* text;
    std::vector<std::unique_ptr<ProgramElement>>* elements;
    std::vector<HostCheckpoint> checkpoints;
};

inline uintptr_t take_expr(std::unique_ptr<Expression> e) {
    return reinterpret_cast<uintptr_t>(e.release());
}
inline std::unique_ptr<Expression> own_expr(uintptr_t h) {
    return std::unique_ptr<Expression>(reinterpret_cast<Expression*>(h));
}
inline uintptr_t take_stmt(std::unique_ptr<Statement> s) {
    return reinterpret_cast<uintptr_t>(s.release());
}
inline std::unique_ptr<Statement> own_stmt(uintptr_t h) {
    return std::unique_ptr<Statement>(reinterpret_cast<Statement*>(h));
}
inline uintptr_t take_var(std::unique_ptr<Variable> v) {
    return reinterpret_cast<uintptr_t>(v.release());
}
inline std::unique_ptr<Variable> own_var(uintptr_t h) {
    return std::unique_ptr<Variable>(reinterpret_cast<Variable*>(h));
}
inline uintptr_t take_symtab(std::unique_ptr<SymbolTable> st) {
    return reinterpret_cast<uintptr_t>(st.release());
}
inline std::unique_ptr<SymbolTable> own_symtab(uintptr_t h) {
    return std::unique_ptr<SymbolTable>(reinterpret_cast<SymbolTable*>(h));
}

SkiaRsRawToken host_lexer_next(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    Token t = h->lexer->next();
    return SkiaRsRawToken{static_cast<int32_t>(t.fKind), t.fOffset, t.fLength};
}

int32_t host_lexer_checkpoint(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return h->lexer->getCheckpoint().fOffset;
}

void host_lexer_rewind(void* c, int32_t offset) {
    auto* h = static_cast<ParserHostCtx*>(c);
    h->lexer->rewindToCheckpoint(Lexer::Checkpoint{offset});
}

void host_report_error(void* c, SkiaRsPosition pos, const uint8_t* ptr, size_t len) {
    auto* h = static_cast<ParserHostCtx*>(c);
    h->compiler->context().fErrors->error(to_cpp_pos(pos), sv_from_raw(ptr, len));
}

size_t host_push_checkpoint(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    Context& ctx = h->compiler->context();
    HostCheckpoint cp;
    cp.reporter = std::make_unique<ForwardingCheckpointReporter>();
    cp.oldReporter = ctx.fErrors;
    ctx.setErrorReporter(cp.reporter.get());
    h->checkpoints.push_back(std::move(cp));
    return h->checkpoints.size();
}

void host_accept_checkpoint(void* c, size_t) {
    auto* h = static_cast<ParserHostCtx*>(c);
    HostCheckpoint cp = std::move(h->checkpoints.back());
    h->checkpoints.pop_back();
    h->compiler->context().setErrorReporter(cp.oldReporter);
    cp.reporter->forwardErrors(cp.oldReporter);
}

void host_rewind_checkpoint(void* c, size_t) {
    auto* h = static_cast<ParserHostCtx*>(c);
    HostCheckpoint cp = std::move(h->checkpoints.back());
    h->checkpoints.pop_back();
    h->compiler->context().setErrorReporter(cp.oldReporter);
}

void host_set_required_sksl_version(void* c, int32_t version) {
    auto* h = static_cast<ParserHostCtx*>(c);
    h->compiler->context().fConfig->fRequiredSkSLVersion = static_cast<Version>(version);
}

bool host_is_builtin_type(void* c, const uint8_t* ptr, size_t len) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return h->compiler->symbolTable()->isBuiltinType(sv_from_raw(ptr, len));
}

bool host_is_type(void* c, const uint8_t* ptr, size_t len) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return h->compiler->symbolTable()->isType(sv_from_raw(ptr, len));
}

SkiaRsTypeLookup host_resolve_type(void* c,
                                   SkiaRsPosition pos,
                                   SkiaRsPosition qualifier_range,
                                   SkiaRsModifiers* mods,
                                   const uint8_t* ptr,
                                   size_t len) {
    auto* h = static_cast<ParserHostCtx*>(c);
    const Context& context = h->compiler->context();
    std::string_view name = sv_from_raw(ptr, len);
    const Symbol* symbol = h->compiler->symbolTable()->find(name);
    if (!symbol) {
        return SkiaRsTypeLookup{reinterpret_cast<uintptr_t>(context.fTypes.fPoison.get()),
                                1, false, false, {}};
    }
    if (!symbol->is<Type>()) {
        return SkiaRsTypeLookup{reinterpret_cast<uintptr_t>(context.fTypes.fPoison.get()),
                                2, false, false, {}};
    }
    const Type* ty = &symbol->as<Type>();
    if (!context.fConfig->isBuiltinCode()) {
        if (!TypeReference::VerifyType(context, ty, to_cpp_pos(pos))) {
            return SkiaRsTypeLookup{reinterpret_cast<uintptr_t>(context.fTypes.fPoison.get()),
                                    3, false, false, {}};
        }
    }
    if (mods) {
        ModifierFlags flags(static_cast<ModifierFlag>(mods->flags));
        ty = ty->applyQualifiers(context, &flags, to_cpp_pos(qualifier_range));
        mods->flags = static_cast<int32_t>(flags.value());
    }
    return SkiaRsTypeLookup{
            reinterpret_cast<uintptr_t>(ty),
            0,
            ty->isInterfaceBlock(),
            ty->matches(*context.fTypes.fInvalid),
            {},
    };
}

uintptr_t host_invalid_type(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return reinterpret_cast<uintptr_t>(h->compiler->context().fTypes.fInvalid.get());
}

uintptr_t host_poison_type(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return reinterpret_cast<uintptr_t>(h->compiler->context().fTypes.fPoison.get());
}

uintptr_t host_array_type(void* c, uintptr_t baseH, int32_t count, SkiaRsPosition pos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    const Context& context = h->compiler->context();
    const Type* base = reinterpret_cast<const Type*>(baseH);
    Position p = to_cpp_pos(pos);
    int converted = base->convertArraySize(context, p, p, count);
    if (!converted) {
        return reinterpret_cast<uintptr_t>(context.fTypes.fPoison.get());
    }
    const Type* arr = h->compiler->symbolTable()->addArrayDimension(context, base, converted);
    return reinterpret_cast<uintptr_t>(arr);
}

uintptr_t host_unsized_array_type(void* c, uintptr_t baseH, SkiaRsPosition pos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    const Context& context = h->compiler->context();
    const Type* base = reinterpret_cast<const Type*>(baseH);
    if (!base->checkIfUsableInArray(context, to_cpp_pos(pos))) {
        return reinterpret_cast<uintptr_t>(context.fTypes.fPoison.get());
    }
    const Type* arr = h->compiler->symbolTable()->addArrayDimension(
            context, base, Type::kUnsizedArray);
    return reinterpret_cast<uintptr_t>(arr);
}

uintptr_t host_push_symbol_table(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    raw_ptr<SymbolTable>& ctxSymbols = h->compiler->context().fSymbolTable;
    auto st = std::make_unique<SymbolTable>(ctxSymbols, ctxSymbols->isBuiltin());
    ctxSymbols = st.get();
    return take_symtab(std::move(st));
}

void host_pop_symbol_table(void* c) {
    auto* h = static_cast<ParserHostCtx*>(c);
    raw_ptr<SymbolTable>& ctxSymbols = h->compiler->context().fSymbolTable;
    ctxSymbols = ctxSymbols->fParent.get();
}

void host_free_symbol_table(void*, uintptr_t symtab) {
    own_symtab(symtab);
}

void host_add_decl_params(void* c, uintptr_t declH, uintptr_t symtabH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    auto* st = reinterpret_cast<SymbolTable*>(symtabH);
    if (decl && st) {
        for (Variable* param : decl->parameters()) {
            st->addWithoutOwnership(h->compiler->context(), param);
        }
    }
}

void host_add_extension(void* c,
                        SkiaRsPosition pos,
                        const uint8_t* namePtr,
                        size_t nameLen,
                        const uint8_t* behPtr,
                        size_t behLen) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<Extension> ext = Extension::Convert(h->compiler->context(),
                                                        to_cpp_pos(pos),
                                                        sv_from_raw(namePtr, nameLen),
                                                        sv_from_raw(behPtr, behLen));
    if (ext) {
        h->elements->push_back(std::move(ext));
    }
}

bool host_add_modifiers_decl(void* c, const SkiaRsModifiers* mods) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<ModifiersDeclaration> decl =
            ModifiersDeclaration::Convert(h->compiler->context(), to_cpp_modifiers(*mods));
    if (!decl) {
        return false;
    }
    h->elements->push_back(std::move(decl));
    return true;
}

uintptr_t host_convert_func_decl(void* c,
                                 SkiaRsPosition pos,
                                 const SkiaRsModifiers* mods,
                                 const uint8_t* namePtr,
                                 size_t nameLen,
                                 const uintptr_t* paramsPtr,
                                 size_t paramsLen,
                                 SkiaRsPosition startPos,
                                 uintptr_t retTypeH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    STArray<8, std::unique_ptr<Variable>> params;
    params.reserve_exact(static_cast<int>(paramsLen));
    for (size_t i = 0; i < paramsLen; ++i) {
        params.push_back(own_var(paramsPtr[i]));
    }
    Modifiers cppMods = to_cpp_modifiers(*mods);
    FunctionDeclaration* decl = FunctionDeclaration::Convert(
            h->compiler->context(),
            to_cpp_pos(pos),
            cppMods,
            sv_from_raw(namePtr, nameLen),
            std::move(params),
            to_cpp_pos(startPos),
            reinterpret_cast<const Type*>(retTypeH));
    return reinterpret_cast<uintptr_t>(decl);
}

bool host_add_func_proto(void* c, uintptr_t declH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    if (!decl) {
        return false;
    }
    h->elements->push_back(std::make_unique<FunctionPrototype>(decl->fPosition, decl));
    return true;
}

bool host_define_func(void* c, SkiaRsPosition pos, uintptr_t declH, uintptr_t bodyH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    std::unique_ptr<Statement> block = own_stmt(bodyH);
    if (!decl || !block) {
        return false;
    }
    SkASSERT(block->is<Block>());
    Position cppPos = to_cpp_pos(pos);
    block->fPosition = cppPos;
    std::unique_ptr<FunctionDefinition> fn =
            FunctionDefinition::Convert(h->compiler->context(), cppPos, *decl, std::move(block));
    if (!fn) {
        return false;
    }
    decl->setDefinition(fn.get());
    h->elements->push_back(std::move(fn));
    return true;
}

void host_add_global_var(void* c,
                         SkiaRsPosition pos,
                         const SkiaRsModifiers* mods,
                         uintptr_t varTypeH,
                         SkiaRsPosition namePos,
                         const uint8_t* namePtr,
                         size_t nameLen,
                         uintptr_t initH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<VarDeclaration> decl = VarDeclaration::Convert(
            h->compiler->context(),
            to_cpp_pos(pos),
            to_cpp_modifiers(*mods),
            *reinterpret_cast<const Type*>(varTypeH),
            to_cpp_pos(namePos),
            sv_from_raw(namePtr, nameLen),
            VariableStorage::kGlobal,
            own_expr(initH));
    if (decl) {
        h->elements->push_back(std::make_unique<GlobalVarDeclaration>(std::move(decl)));
    }
}

uintptr_t host_convert_local_var(void* c,
                                 SkiaRsPosition pos,
                                 const SkiaRsModifiers* mods,
                                 uintptr_t varTypeH,
                                 SkiaRsPosition namePos,
                                 const uint8_t* namePtr,
                                 size_t nameLen,
                                 uintptr_t initH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<Statement> decl = VarDeclaration::Convert(
            h->compiler->context(),
            to_cpp_pos(pos),
            to_cpp_modifiers(*mods),
            *reinterpret_cast<const Type*>(varTypeH),
            to_cpp_pos(namePos),
            sv_from_raw(namePtr, nameLen),
            VariableStorage::kLocal,
            own_expr(initH));
    return take_stmt(std::move(decl));
}

uintptr_t host_make_compound_stmt(void*, uintptr_t existingH, uintptr_t additionalH) {
    return take_stmt(Block::MakeCompoundStatement(own_stmt(existingH), own_stmt(additionalH)));
}

TArray<Field> convert_fields(const std::string& text,
                             const SkiaRsParsedField* fieldsPtr,
                             size_t fieldsLen) {
    TArray<Field> out;
    out.reserve_exact(static_cast<int>(fieldsLen));
    for (size_t i = 0; i < fieldsLen; ++i) {
        const SkiaRsParsedField& f = fieldsPtr[i];
        std::string_view name(text.data() + f.name_offset, static_cast<size_t>(f.name_len));
        out.push_back(Field(to_cpp_pos(f.pos),
                            to_cpp_layout(f.layout),
                            ModifierFlags(static_cast<ModifierFlag>(f.modifier_flags)),
                            name,
                            reinterpret_cast<const Type*>(f.type_handle)));
    }
    return out;
}

uintptr_t host_convert_struct(void* c,
                              SkiaRsPosition pos,
                              const uint8_t* namePtr,
                              size_t nameLen,
                              const SkiaRsParsedField* fieldsPtr,
                              size_t fieldsLen) {
    auto* h = static_cast<ParserHostCtx*>(c);
    TArray<Field> fields = convert_fields(*h->text, fieldsPtr, fieldsLen);
    std::unique_ptr<StructDefinition> def = StructDefinition::Convert(
            h->compiler->context(), to_cpp_pos(pos), sv_from_raw(namePtr, nameLen),
            std::move(fields));
    if (!def) {
        return 0;
    }
    const Type* ty = &def->type();
    h->elements->push_back(std::move(def));
    return reinterpret_cast<uintptr_t>(ty);
}

uintptr_t host_convert_param(void* c,
                             SkiaRsPosition pos,
                             const SkiaRsModifiers* mods,
                             uintptr_t paramTypeH,
                             SkiaRsPosition namePos,
                             const uint8_t* namePtr,
                             size_t nameLen,
                             int8_t storage) {
    auto* h = static_cast<ParserHostCtx*>(c);
    Modifiers cppMods = to_cpp_modifiers(*mods);
    std::unique_ptr<Variable> v = Variable::Convert(
            h->compiler->context(),
            to_cpp_pos(pos),
            cppMods.fPosition,
            cppMods.fLayout,
            cppMods.fFlags,
            reinterpret_cast<const Type*>(paramTypeH),
            to_cpp_pos(namePos),
            sv_from_raw(namePtr, nameLen),
            static_cast<VariableStorage>(storage));
    return take_var(std::move(v));
}

bool host_convert_interface_block(void* c,
                                  SkiaRsPosition pos,
                                  const SkiaRsModifiers* mods,
                                  const uint8_t* typeNamePtr,
                                  size_t typeNameLen,
                                  const SkiaRsParsedField* fieldsPtr,
                                  size_t fieldsLen,
                                  const uint8_t* instNamePtr,
                                  size_t instNameLen,
                                  int64_t arraySize) {
    auto* h = static_cast<ParserHostCtx*>(c);
    TArray<Field> fields = convert_fields(*h->text, fieldsPtr, fieldsLen);
    std::unique_ptr<InterfaceBlock> ib = InterfaceBlock::Convert(
            h->compiler->context(),
            to_cpp_pos(pos),
            to_cpp_modifiers(*mods),
            sv_from_raw(typeNamePtr, typeNameLen),
            std::move(fields),
            sv_from_raw(instNamePtr, instNameLen),
            arraySize);
    if (ib) {
        h->elements->push_back(std::move(ib));
        return true;
    }
    return false;
}

uintptr_t host_make_nop(void*) {
    return take_stmt(Nop::Make());
}

uintptr_t host_stmt_or_nop(void*, SkiaRsPosition pos, uintptr_t stmtH) {
    std::unique_ptr<Statement> stmt = own_stmt(stmtH);
    if (!stmt) {
        stmt = Nop::Make();
    }
    Position cppPos = to_cpp_pos(pos);
    if (cppPos.valid() && !stmt->position().valid()) {
        stmt->setPosition(cppPos);
    }
    return take_stmt(std::move(stmt));
}

uintptr_t host_make_block(void*,
                          SkiaRsPosition pos,
                          const uintptr_t* stmtsPtr,
                          size_t stmtsLen,
                          int32_t blockKind,
                          uintptr_t symtabH,
                          bool forceRealBlock) {
    StatementArray arr;
    arr.reserve_exact(static_cast<int>(stmtsLen));
    for (size_t i = 0; i < stmtsLen; ++i) {
        arr.push_back(own_stmt(stmtsPtr[i]));
    }
    auto kind = static_cast<Block::Kind>(blockKind);
    if (forceRealBlock) {
        return take_stmt(Block::MakeBlock(to_cpp_pos(pos), std::move(arr), kind,
                                          own_symtab(symtabH)));
    }
    return take_stmt(Block::Make(to_cpp_pos(pos), std::move(arr), kind, own_symtab(symtabH)));
}

uintptr_t host_convert_if(void* c,
                          SkiaRsPosition pos,
                          uintptr_t testH,
                          uintptr_t ifTrueH,
                          uintptr_t ifFalseH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_stmt(IfStatement::Convert(h->compiler->context(),
                                          to_cpp_pos(pos),
                                          own_expr(testH),
                                          own_stmt(ifTrueH),
                                          own_stmt(ifFalseH)));
}

uintptr_t host_convert_do(void* c, SkiaRsPosition pos, uintptr_t bodyH, uintptr_t testH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_stmt(DoStatement::Convert(h->compiler->context(),
                                          to_cpp_pos(pos),
                                          own_stmt(bodyH),
                                          own_expr(testH)));
}

uintptr_t host_convert_while(void* c, SkiaRsPosition pos, uintptr_t testH, uintptr_t bodyH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_stmt(ForStatement::ConvertWhile(h->compiler->context(),
                                                to_cpp_pos(pos),
                                                own_expr(testH),
                                                own_stmt(bodyH)));
}

uintptr_t host_convert_for(void* c,
                           SkiaRsPosition pos,
                           SkiaRsForLoopPositions lp,
                           uintptr_t initH,
                           uintptr_t testH,
                           uintptr_t nextH,
                           uintptr_t bodyH,
                           uintptr_t symtabH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    ForLoopPositions loopPositions{
            to_cpp_pos(lp.init_pos),
            to_cpp_pos(lp.condition_pos),
            to_cpp_pos(lp.next_pos),
    };
    return take_stmt(ForStatement::Convert(h->compiler->context(),
                                           to_cpp_pos(pos),
                                           loopPositions,
                                           own_stmt(initH),
                                           own_expr(testH),
                                           own_expr(nextH),
                                           own_stmt(bodyH),
                                           own_symtab(symtabH)));
}

uintptr_t host_convert_switch(void* c,
                              SkiaRsPosition pos,
                              uintptr_t valueH,
                              const uintptr_t* caseValsPtr,
                              const uintptr_t* caseBlocksPtr,
                              size_t caseCount,
                              uintptr_t symtabH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    ExpressionArray vals;
    StatementArray blocks;
    vals.reserve_exact(static_cast<int>(caseCount));
    blocks.reserve_exact(static_cast<int>(caseCount));
    for (size_t i = 0; i < caseCount; ++i) {
        vals.push_back(own_expr(caseValsPtr[i]));
        blocks.push_back(own_stmt(caseBlocksPtr[i]));
    }
    return take_stmt(SwitchStatement::Convert(h->compiler->context(),
                                              to_cpp_pos(pos),
                                              own_expr(valueH),
                                              std::move(vals),
                                              std::move(blocks),
                                              own_symtab(symtabH)));
}

uintptr_t host_make_return(void*, SkiaRsPosition pos, uintptr_t exprH) {
    return take_stmt(ReturnStatement::Make(to_cpp_pos(pos), own_expr(exprH)));
}

uintptr_t host_make_break(void*, SkiaRsPosition pos) {
    return take_stmt(BreakStatement::Make(to_cpp_pos(pos)));
}

uintptr_t host_make_continue(void*, SkiaRsPosition pos) {
    return take_stmt(ContinueStatement::Make(to_cpp_pos(pos)));
}

uintptr_t host_convert_discard(void* c, SkiaRsPosition pos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_stmt(DiscardStatement::Convert(h->compiler->context(), to_cpp_pos(pos)));
}

uintptr_t host_convert_expr_stmt(void* c, uintptr_t exprH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_stmt(ExpressionStatement::Convert(h->compiler->context(), own_expr(exprH)));
}

uintptr_t host_make_poison(void* c, SkiaRsPosition pos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(Poison::Make(to_cpp_pos(pos), h->compiler->context()));
}

uintptr_t host_expr_or_poison(void* c, SkiaRsPosition pos, uintptr_t exprH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<Expression> expr = own_expr(exprH);
    Position cppPos = to_cpp_pos(pos);
    if (!expr) {
        expr = Poison::Make(cppPos, h->compiler->context());
    }
    SkASSERTF(!cppPos.valid() || expr->position() == cppPos,
              "expected expression position (%d-%d), but received (%d-%d)",
              cppPos.startOffset(), cppPos.endOffset(),
              expr->position().startOffset(), expr->position().endOffset());
    return take_expr(std::move(expr));
}

SkiaRsPosition host_expr_position(void*, uintptr_t exprH) {
    auto* expr = reinterpret_cast<Expression*>(exprH);
    return expr ? to_rs_pos(expr->position()) : SkiaRsPosition{-1, -1};
}

void host_set_expr_position(void*, uintptr_t exprH, SkiaRsPosition pos) {
    auto* expr = reinterpret_cast<Expression*>(exprH);
    if (expr) {
        expr->setPosition(to_cpp_pos(pos));
    }
}

bool host_expr_is_poison(void*, uintptr_t exprH) {
    auto* expr = reinterpret_cast<Expression*>(exprH);
    return expr && expr->is<Poison>();
}

bool host_expr_get_constant_int(void*, uintptr_t exprH, int64_t* out) {
    auto* expr = reinterpret_cast<Expression*>(exprH);
    if (!expr) {
        return false;
    }
    SKSL_INT val = 0;
    if (ConstantFolder::GetConstantInt(*expr, &val)) {
        *out = val;
        return true;
    }
    return false;
}

uintptr_t host_instantiate_symbol_ref(void* c,
                                      const uint8_t* namePtr,
                                      size_t nameLen,
                                      SkiaRsPosition pos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(h->compiler->symbolTable()->instantiateSymbolRef(
            h->compiler->context(), sv_from_raw(namePtr, nameLen), to_cpp_pos(pos)));
}

uintptr_t host_make_int_literal(void* c, SkiaRsPosition pos, int64_t val) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(Literal::MakeInt(h->compiler->context(), to_cpp_pos(pos), val));
}

uintptr_t host_make_float_literal(void* c, SkiaRsPosition pos, float val) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(Literal::MakeFloat(h->compiler->context(), to_cpp_pos(pos), val));
}

uintptr_t host_make_bool_literal(void* c, SkiaRsPosition pos, bool val) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(Literal::MakeBool(h->compiler->context(), to_cpp_pos(pos), val));
}

uintptr_t host_convert_binary(void* c,
                              SkiaRsPosition pos,
                              uintptr_t leftH,
                              uint8_t op,
                              uintptr_t rightH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(BinaryExpression::Convert(h->compiler->context(),
                                               to_cpp_pos(pos),
                                               own_expr(leftH),
                                               static_cast<Operator::Kind>(op),
                                               own_expr(rightH)));
}

uintptr_t host_convert_ternary(void* c,
                               SkiaRsPosition pos,
                               uintptr_t testH,
                               uintptr_t ifTrueH,
                               uintptr_t ifFalseH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(TernaryExpression::Convert(h->compiler->context(),
                                                to_cpp_pos(pos),
                                                own_expr(testH),
                                                own_expr(ifTrueH),
                                                own_expr(ifFalseH)));
}

uintptr_t host_convert_prefix(void* c, SkiaRsPosition pos, uint8_t op, uintptr_t operandH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(PrefixExpression::Convert(h->compiler->context(),
                                               to_cpp_pos(pos),
                                               static_cast<Operator::Kind>(op),
                                               own_expr(operandH)));
}

uintptr_t host_convert_postfix(void* c, SkiaRsPosition pos, uintptr_t operandH, uint8_t op) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(PostfixExpression::Convert(h->compiler->context(),
                                                to_cpp_pos(pos),
                                                own_expr(operandH),
                                                static_cast<Operator::Kind>(op)));
}

uintptr_t host_convert_index(void* c, SkiaRsPosition pos, uintptr_t baseH, uintptr_t indexH) {
    auto* h = static_cast<ParserHostCtx*>(c);
    return take_expr(IndexExpression::Convert(h->compiler->context(),
                                              to_cpp_pos(pos),
                                              own_expr(baseH),
                                              own_expr(indexH)));
}

uintptr_t host_convert_swizzle_or_field(void* c,
                                        SkiaRsPosition pos,
                                        uintptr_t baseH,
                                        const uint8_t* maskPtr,
                                        size_t maskLen,
                                        SkiaRsPosition maskPos) {
    auto* h = static_cast<ParserHostCtx*>(c);
    std::unique_ptr<Expression> base = own_expr(baseH);
    std::string_view mask = sv_from_raw(maskPtr, maskLen);
    Position cppPos = to_cpp_pos(pos);
    if (!base->type().isVector() && !base->type().isScalar()) {
        return take_expr(FieldAccess::Convert(h->compiler->context(), cppPos,
                                              std::move(base), mask));
    }
    return take_expr(Swizzle::Convert(h->compiler->context(), cppPos, to_cpp_pos(maskPos),
                                      std::move(base), mask));
}

uintptr_t host_convert_call(void* c,
                            SkiaRsPosition pos,
                            uintptr_t baseH,
                            const uintptr_t* argsPtr,
                            size_t argsLen) {
    auto* h = static_cast<ParserHostCtx*>(c);
    ExpressionArray args;
    args.reserve_exact(static_cast<int>(argsLen));
    for (size_t i = 0; i < argsLen; ++i) {
        args.push_back(own_expr(argsPtr[i]));
    }
    return take_expr(FunctionCall::Convert(h->compiler->context(),
                                           to_cpp_pos(pos),
                                           own_expr(baseH),
                                           std::move(args)));
}

void host_free_expr(void*, uintptr_t h) { own_expr(h); }
void host_free_stmt(void*, uintptr_t h) { own_stmt(h); }
void host_free_var(void*, uintptr_t h) { own_var(h); }

static constexpr SkiaRsParserHostVTable kParserHostVTable = {
    host_lexer_next,
    host_lexer_checkpoint,
    host_lexer_rewind,
    host_report_error,
    host_push_checkpoint,
    host_accept_checkpoint,
    host_rewind_checkpoint,
    host_set_required_sksl_version,
    host_is_builtin_type,
    host_is_type,
    host_resolve_type,
    host_invalid_type,
    host_poison_type,
    host_array_type,
    host_unsized_array_type,
    host_push_symbol_table,
    host_pop_symbol_table,
    host_free_symbol_table,
    host_add_decl_params,
    host_add_extension,
    host_add_modifiers_decl,
    host_convert_func_decl,
    host_add_func_proto,
    host_define_func,
    host_add_global_var,
    host_convert_local_var,
    host_make_compound_stmt,
    host_convert_struct,
    host_convert_param,
    host_convert_interface_block,
    host_make_nop,
    host_stmt_or_nop,
    host_make_block,
    host_convert_if,
    host_convert_do,
    host_convert_while,
    host_convert_for,
    host_convert_switch,
    host_make_return,
    host_make_break,
    host_make_continue,
    host_convert_discard,
    host_convert_expr_stmt,
    host_make_poison,
    host_expr_or_poison,
    host_expr_position,
    host_set_expr_position,
    host_expr_is_poison,
    host_expr_get_constant_int,
    host_instantiate_symbol_ref,
    host_make_int_literal,
    host_make_float_literal,
    host_make_bool_literal,
    host_convert_binary,
    host_convert_ternary,
    host_convert_prefix,
    host_convert_postfix,
    host_convert_index,
    host_convert_swizzle_or_field,
    host_convert_call,
    host_free_expr,
    host_free_stmt,
    host_free_var,
};

}  // namespace

// ============================================================================
// SkSL::Parser Public & Private Methods (1:1 symbol parity with SkSLParser.o)
// ============================================================================

Parser::Parser(Compiler* compiler,
               const ProgramSettings& settings,
               ProgramKind kind,
               std::unique_ptr<std::string> text)
        : fCompiler(*compiler)
        , fSettings(settings)
        , fKind(kind)
        , fText(std::move(text))
        , fPushback(Token::Kind::TK_NONE, /*offset=*/-1, /*length=*/-1) {
    fLexer.start(*fText);
}

Parser::~Parser() = default;

SymbolTable* Parser::symbolTable() {
    return fCompiler.symbolTable();
}

std::string_view Parser::text(Token token) {
    return std::string_view(fText->data() + token.fOffset, token.fLength);
}

Position Parser::position(Token t) {
    if (t.fOffset >= 0) {
        return Position::Range(t.fOffset, t.fOffset + t.fLength);
    }
    return Position();
}

void Parser::error(Token token, std::string_view msg) {
    this->error(this->position(token), msg);
}

void Parser::error(Position position, std::string_view msg) {
    fCompiler.context().fErrors->error(position, msg);
}

Position Parser::rangeFrom(Position start) {
    int offset = fPushback.fKind != Token::Kind::TK_NONE ? fPushback.fOffset
                                                         : fLexer.getCheckpoint().fOffset;
    return Position::Range(start.startOffset(), offset);
}

Position Parser::rangeFrom(Token start) {
    return this->rangeFrom(this->position(start));
}

std::unique_ptr<Program> Parser::programInheritingFrom(const SkSL::Module* module) {
    this->declarations();
    std::unique_ptr<Program> result;
    if (fCompiler.errorReporter().errorCount() == 0) {
        result = fCompiler.releaseProgram(std::move(fText), std::move(fProgramElements));
    } else {
        fProgramElements.clear();
    }
    return result;
}

std::unique_ptr<SkSL::Module> Parser::moduleInheritingFrom(const SkSL::Module* parentModule) {
    this->declarations();
    this->symbolTable()->takeOwnershipOfString(std::move(*fText));
    auto result = std::make_unique<SkSL::Module>();
    result->fParent = parentModule;
    result->fSymbols = std::move(fCompiler.fGlobalSymbols);
    result->fElements = std::move(fProgramElements);
    result->fModuleType = fCompiler.context().fConfig->fModuleType;
    return result;
}

void Parser::declarations() {
    fEncounteredFatalError = false;
    ParserHostCtx ctx{&fCompiler, &fLexer, fText.get(), &fProgramElements, {}};
    bool fatal = false;
    skia_rs_sksl_parser_parse_declarations(
            reinterpret_cast<const uint8_t*>(fText->data()),
            fText->size(),
            static_cast<int8_t>(fKind),
            &kParserHostVTable,
            &ctx,
            &fatal);
    fEncounteredFatalError = fatal;
}

Token Parser::nextRawToken() {
    Token token;
    if (fPushback.fKind != Token::Kind::TK_NONE) {
        token = fPushback;
        fPushback.fKind = Token::Kind::TK_NONE;
    } else {
        token = fLexer.next();
        switch (token.fKind) {
            case Token::Kind::TK_PRIVATE_IDENTIFIER:
                if (ProgramConfig::AllowsPrivateIdentifiers(fKind)) {
                    token.fKind = Token::Kind::TK_IDENTIFIER;
                    break;
                }
                [[fallthrough]];
            case Token::Kind::TK_RESERVED:
                this->error(token, "name '" + std::string(this->text(token)) + "' is reserved");
                token.fKind = Token::Kind::TK_IDENTIFIER;
                break;
            case Token::Kind::TK_BAD_OCTAL:
                this->error(token, "'" + std::string(this->text(token)) +
                                   "' is not a valid octal number");
                break;
            default:
                break;
        }
    }
    return token;
}

bool Parser::expectNewline() {
    Token token = this->nextRawToken();
    if (token.fKind == Token::Kind::TK_WHITESPACE) {
        std::string_view tokenText = this->text(token);
        if (tokenText.find_first_of('\r') != std::string_view::npos ||
            tokenText.find_first_of('\n') != std::string_view::npos) {
            return true;
        }
    }
    this->pushback(token);
    return false;
}

Token Parser::nextToken() {
    for (;;) {
        Token token = this->nextRawToken();
        if (!skia_rs_sksl_parser_is_whitespace_token(static_cast<int32_t>(token.fKind))) {
            return token;
        }
    }
}

void Parser::pushback(Token t) {
    SkASSERT(fPushback.fKind == Token::Kind::TK_NONE);
    fPushback = t;
}

Token Parser::peek() {
    if (fPushback.fKind == Token::Kind::TK_NONE) {
        fPushback = this->nextToken();
    }
    return fPushback;
}

bool Parser::checkNext(Token::Kind kind, Token* result) {
    if (fPushback.fKind != Token::Kind::TK_NONE && fPushback.fKind != kind) {
        return false;
    }
    Token next = this->nextToken();
    if (next.fKind == kind) {
        if (result) {
            *result = next;
        }
        return true;
    }
    this->pushback(next);
    return false;
}

bool Parser::expect(Token::Kind kind, const char* expected, Token* result) {
    Token next = this->nextToken();
    if (next.fKind == kind) {
        if (result) {
            *result = next;
        }
        return true;
    }
    this->error(next, "expected " + std::string(expected) + ", but found '" +
                      std::string(this->text(next)) + "'");
    this->fEncounteredFatalError = true;
    return false;
}

bool Parser::expectIdentifier(Token* result) {
    if (!this->expect(Token::Kind::TK_IDENTIFIER, "an identifier", result)) {
        return false;
    }
    if (this->symbolTable()->isBuiltinType(this->text(*result))) {
        this->error(*result, "expected an identifier, but found type '" +
                             std::string(this->text(*result)) + "'");
        this->fEncounteredFatalError = true;
        return false;
    }
    return true;
}

bool Parser::checkIdentifier(Token* result) {
    if (!this->checkNext(Token::Kind::TK_IDENTIFIER, result)) {
        return false;
    }
    if (this->symbolTable()->isBuiltinType(this->text(*result))) {
        this->pushback(*result);
        return false;
    }
    return true;
}

void Parser::extensionDirective(Position start) {
    Token name;
    if (!this->expectIdentifier(&name) || !this->expect(Token::Kind::TK_COLON, "':'")) {
        return;
    }
    Token behavior;
    if (!this->expect(Token::Kind::TK_IDENTIFIER, "an identifier", &behavior)) {
        return;
    }
    if (this->expectNewline()) {
        std::unique_ptr<SkSL::Extension> ext = Extension::Convert(fCompiler.context(),
                                                                  this->rangeFrom(start),
                                                                  this->text(name),
                                                                  this->text(behavior));
        if (ext) {
            fProgramElements.push_back(std::move(ext));
        }
    } else {
        this->error(start, "invalid #extension directive");
    }
}

void Parser::versionDirective(Position start, bool allowVersion) {
    if (!allowVersion) {
        this->error(start, "#version directive must appear before anything else");
        return;
    }
    SKSL_INT version;
    if (!this->intLiteral(&version)) {
        return;
    }
    switch (version) {
        case 100: fCompiler.context().fConfig->fRequiredSkSLVersion = Version::k100; break;
        case 300: fCompiler.context().fConfig->fRequiredSkSLVersion = Version::k300; break;
        default:
            this->error(start, "unsupported version number");
            return;
    }
    if (!this->expectNewline()) {
        this->error(start, "invalid #version directive");
    }
}

void Parser::directive(bool allowVersion) {
    Token start;
    if (!this->expect(Token::Kind::TK_DIRECTIVE, "a directive", &start)) {
        return;
    }
    std::string_view t = this->text(start);
    if (t == "#extension") {
        this->extensionDirective(this->position(start));
        return;
    }
    if (t == "#version") {
        this->versionDirective(this->position(start), allowVersion);
        return;
    }
    this->error(start, "unsupported directive '" + std::string(t) + "'");
}

bool Parser::modifiersDeclarationEnd(const SkSL::Modifiers& mods) {
    std::unique_ptr<ModifiersDeclaration> decl =
            ModifiersDeclaration::Convert(fCompiler.context(), mods);
    if (!decl) {
        return false;
    }
    fProgramElements.push_back(std::move(decl));
    return true;
}

bool Parser::declaration() {
    Token start = this->peek();
    if (start.fKind == Token::Kind::TK_SEMICOLON) {
        this->nextToken();
        this->error(start, "expected a declaration, but found ';'");
        return false;
    }
    Modifiers mods = this->modifiers();
    Token lookahead = this->peek();
    if (lookahead.fKind == Token::Kind::TK_IDENTIFIER &&
        !this->symbolTable()->isType(this->text(lookahead))) {
        return this->interfaceBlock(mods);
    }
    if (lookahead.fKind == Token::Kind::TK_SEMICOLON) {
        this->nextToken();
        return this->modifiersDeclarationEnd(mods);
    }
    if (lookahead.fKind == Token::Kind::TK_STRUCT) {
        this->structVarDeclaration(this->position(start), mods);
        return true;
    }
    const Type* ty = this->type(&mods);
    if (!ty) {
        return false;
    }
    Token name;
    if (!this->expectIdentifier(&name)) {
        return false;
    }
    if (this->checkNext(Token::Kind::TK_LPAREN)) {
        return this->functionDeclarationEnd(this->position(start), mods, ty, name);
    }
    this->globalVarDeclarationEnd(this->position(start), mods, ty, name);
    return true;
}

bool Parser::functionDeclarationEnd(Position start,
                                    Modifiers& mods,
                                    const Type* returnType,
                                    const Token& name) {
    Token lookahead = this->peek();
    bool validParams = true;
    STArray<8, std::unique_ptr<Variable>> parameters;
    if (lookahead.fKind == Token::Kind::TK_RPAREN) {
    } else if (lookahead.fKind == Token::Kind::TK_IDENTIFIER && this->text(lookahead) == "void") {
        this->nextToken();
    } else {
        for (;;) {
            std::unique_ptr<Variable> param;
            if (!this->parameter(&param)) {
                return false;
            }
            validParams = validParams && param;
            parameters.push_back(std::move(param));
            if (!this->checkNext(Token::Kind::TK_COMMA)) {
                break;
            }
        }
    }
    if (!this->expect(Token::Kind::TK_RPAREN, "')'")) {
        return false;
    }
    FunctionDeclaration* decl = nullptr;
    if (validParams) {
        decl = FunctionDeclaration::Convert(fCompiler.context(), this->rangeFrom(start), mods,
                                            this->text(name), std::move(parameters), start,
                                            returnType);
    }
    if (this->checkNext(Token::Kind::TK_SEMICOLON)) {
        return this->prototypeFunction(decl);
    }
    return this->defineFunction(decl);
}

bool Parser::prototypeFunction(SkSL::FunctionDeclaration* decl) {
    if (!decl) {
        return false;
    }
    fProgramElements.push_back(std::make_unique<FunctionPrototype>(decl->fPosition, decl));
    return true;
}

bool Parser::defineFunction(SkSL::FunctionDeclaration* decl) {
    const Context& context = fCompiler.context();
    Token bodyStart = this->peek();
    std::unique_ptr<SymbolTable> symbolTable;
    std::unique_ptr<Statement> body;
    {
        AutoSymbolTable symbols(this, &symbolTable);
        if (decl) {
            for (Variable* param : decl->parameters()) {
                symbolTable->addWithoutOwnership(fCompiler.context(), param);
            }
        }
        body = this->block(/*introduceNewScope=*/false, &symbolTable);
    }
    if (!decl || !body) {
        return false;
    }
    SkASSERT(body->is<Block>());
    Position pos = this->rangeFrom(bodyStart);
    body->fPosition = pos;
    std::unique_ptr<FunctionDefinition> fn =
            FunctionDefinition::Convert(context, pos, *decl, std::move(body));
    if (!fn) {
        return false;
    }
    decl->setDefinition(fn.get());
    fProgramElements.push_back(std::move(fn));
    return true;
}

bool Parser::arraySize(SKSL_INT* outResult) {
    *outResult = 1;
    Token next = this->peek();
    if (next.fKind == Token::Kind::TK_RBRACKET) {
        this->error(this->position(next), "unsized arrays are not permitted here");
        return true;
    }
    std::unique_ptr<Expression> sizeLiteral = this->expression();
    if (!sizeLiteral) {
        return false;
    }
    if (!sizeLiteral->is<Poison>()) {
        SKSL_INT size;
        if (!ConstantFolder::GetConstantInt(*sizeLiteral, &size)) {
            this->error(sizeLiteral->fPosition, "array size must be an integer");
            return true;
        }
        if (size > INT32_MAX) {
            this->error(sizeLiteral->fPosition, "array size out of bounds");
            return true;
        }
        if (size <= 0) {
            this->error(sizeLiteral->fPosition, "array size must be positive");
            return true;
        }
        *outResult = size;
    }
    return true;
}

const Type* Parser::arrayType(const Type* base, int count, Position pos) {
    const Context& context = fCompiler.context();
    count = base->convertArraySize(context, pos, pos, count);
    if (!count) {
        return context.fTypes.fPoison.get();
    }
    return this->symbolTable()->addArrayDimension(context, base, count);
}

const Type* Parser::unsizedArrayType(const Type* base, Position pos) {
    const Context& context = fCompiler.context();
    if (!base->checkIfUsableInArray(context, pos)) {
        return context.fTypes.fPoison.get();
    }
    return this->symbolTable()->addArrayDimension(context, base, Type::kUnsizedArray);
}

bool Parser::parseArrayDimensions(Position pos, const Type** ty) {
    Token next;
    while (this->checkNext(Token::Kind::TK_LBRACKET, &next)) {
        if (this->checkNext(Token::Kind::TK_RBRACKET)) {
            if (this->allowUnsizedArrays()) {
                *ty = this->unsizedArrayType(*ty, this->rangeFrom(pos));
            } else {
                this->error(this->rangeFrom(pos), "unsized arrays are not permitted here");
            }
        } else {
            SKSL_INT size;
            if (!this->arraySize(&size) || !this->expect(Token::Kind::TK_RBRACKET, "']'")) {
                return false;
            }
            *ty = this->arrayType(*ty, size, this->rangeFrom(pos));
        }
    }
    return true;
}

bool Parser::parseInitializer(Position, std::unique_ptr<Expression>* initializer) {
    if (this->checkNext(Token::Kind::TK_EQ)) {
        *initializer = this->assignmentExpression();
        return *initializer != nullptr;
    }
    return true;
}

void Parser::addGlobalVarDeclaration(std::unique_ptr<VarDeclaration> decl) {
    if (decl) {
        fProgramElements.push_back(std::make_unique<GlobalVarDeclaration>(std::move(decl)));
    }
}

void Parser::globalVarDeclarationEnd(Position pos,
                                     const Modifiers& mods,
                                     const Type* baseType,
                                     Token name) {
    const Type* ty = baseType;
    std::unique_ptr<Expression> init;
    if (!this->parseArrayDimensions(pos, &ty) || !this->parseInitializer(pos, &init)) {
        return;
    }
    this->addGlobalVarDeclaration(VarDeclaration::Convert(fCompiler.context(), this->rangeFrom(pos),
                                                          mods, *ty, this->position(name),
                                                          this->text(name),
                                                          VariableStorage::kGlobal,
                                                          std::move(init)));
    while (this->checkNext(Token::Kind::TK_COMMA)) {
        ty = baseType;
        Token identName;
        std::unique_ptr<Expression> anotherInit;
        if (!this->expectIdentifier(&identName) || !this->parseArrayDimensions(pos, &ty) ||
            !this->parseInitializer(pos, &anotherInit)) {
            return;
        }
        this->addGlobalVarDeclaration(VarDeclaration::Convert(fCompiler.context(),
                                                              this->rangeFrom(identName), mods, *ty,
                                                              this->position(identName),
                                                              this->text(identName),
                                                              VariableStorage::kGlobal,
                                                              std::move(anotherInit)));
    }
    this->expect(Token::Kind::TK_SEMICOLON, "';'");
}

std::unique_ptr<Statement> Parser::localVarDeclarationEnd(Position pos,
                                                          const Modifiers& mods,
                                                          const Type* baseType,
                                                          Token name) {
    const Type* ty = baseType;
    std::unique_ptr<Expression> init;
    if (!this->parseArrayDimensions(pos, &ty) || !this->parseInitializer(pos, &init)) {
        return nullptr;
    }
    std::unique_ptr<Statement> result = VarDeclaration::Convert(
            fCompiler.context(), this->rangeFrom(pos), mods, *ty, this->position(name),
            this->text(name), VariableStorage::kLocal, std::move(init));
    for (;;) {
        if (!this->checkNext(Token::Kind::TK_COMMA)) {
            this->expect(Token::Kind::TK_SEMICOLON, "';'");
            break;
        }
        ty = baseType;
        Token identName;
        std::unique_ptr<Expression> anotherInit;
        if (!this->expectIdentifier(&identName) || !this->parseArrayDimensions(pos, &ty) ||
            !this->parseInitializer(pos, &anotherInit)) {
            break;
        }
        std::unique_ptr<Statement> next = VarDeclaration::Convert(
                fCompiler.context(), this->rangeFrom(identName), mods, *ty,
                this->position(identName), this->text(identName), VariableStorage::kLocal,
                std::move(anotherInit));
        result = Block::MakeCompoundStatement(std::move(result), std::move(next));
    }
    return this->statementOrNop(this->rangeFrom(pos), std::move(result));
}

std::unique_ptr<Statement> Parser::varDeclarationsOrExpressionStatement() {
    Token nextTok = this->peek();
    if (nextTok.fKind == Token::Kind::TK_CONST) {
        return this->varDeclarations();
    }
    if (nextTok.fKind == Token::Kind::TK_HIGHP || nextTok.fKind == Token::Kind::TK_MEDIUMP ||
        nextTok.fKind == Token::Kind::TK_LOWP || this->symbolTable()->isType(this->text(nextTok))) {
        Checkpoint cp(this);
        VarDeclarationsPrefix prefix;
        if (this->varDeclarationsPrefix(&prefix)) {
            cp.accept();
            return this->localVarDeclarationEnd(prefix.fPosition, prefix.fModifiers, prefix.fType,
                                                prefix.fName);
        }
        cp.rewind();
    }
    return this->expressionStatement();
}

bool Parser::varDeclarationsPrefix(VarDeclarationsPrefix* prefixData) {
    prefixData->fPosition = this->position(this->peek());
    prefixData->fModifiers = this->modifiers();
    prefixData->fType = this->type(&prefixData->fModifiers);
    if (!prefixData->fType) {
        return false;
    }
    return this->expectIdentifier(&prefixData->fName);
}

std::unique_ptr<Statement> Parser::varDeclarations() {
    VarDeclarationsPrefix prefix;
    if (!this->varDeclarationsPrefix(&prefix)) {
        return nullptr;
    }
    return this->localVarDeclarationEnd(prefix.fPosition, prefix.fModifiers, prefix.fType,
                                        prefix.fName);
}

const Type* Parser::structDeclaration() {
    AutoDepth depth(this);
    Position start = this->position(this->peek());
    Token name;
    if (!this->expect(Token::Kind::TK_STRUCT, "'struct'") || !this->expectIdentifier(&name) ||
        !this->expect(Token::Kind::TK_LBRACE, "'{'") || !depth.increase()) {
        return nullptr;
    }
    TArray<Field> fields;
    while (!this->checkNext(Token::Kind::TK_RBRACE)) {
        Token fieldStart = this->peek();
        Modifiers mods = this->modifiers();
        const Type* ty = this->type(&mods);
        if (!ty) {
            return nullptr;
        }
        do {
            const Type* actualType = ty;
            Token memberName;
            if (!this->expectIdentifier(&memberName)) {
                return nullptr;
            }
            while (this->checkNext(Token::Kind::TK_LBRACKET)) {
                SKSL_INT size;
                if (!this->arraySize(&size) || !this->expect(Token::Kind::TK_RBRACKET, "']'")) {
                    return nullptr;
                }
                actualType = this->arrayType(actualType, size,
                                             this->rangeFrom(this->position(fieldStart)));
            }
            fields.push_back(Field(this->rangeFrom(fieldStart), mods.fLayout, mods.fFlags,
                                   this->text(memberName), actualType));
        } while (this->checkNext(Token::Kind::TK_COMMA));
        if (!this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
            return nullptr;
        }
    }
    std::unique_ptr<StructDefinition> def = StructDefinition::Convert(
            fCompiler.context(), this->rangeFrom(start), this->text(name), std::move(fields));
    if (!def) {
        return nullptr;
    }
    const Type* result = &def->type();
    fProgramElements.push_back(std::move(def));
    return result;
}

void Parser::structVarDeclaration(Position, const Modifiers& mods) {
    const Type* ty = this->structDeclaration();
    if (!ty) {
        return;
    }
    Token name;
    if (this->checkIdentifier(&name)) {
        this->globalVarDeclarationEnd(this->rangeFrom(name), mods, ty, name);
    } else {
        this->expect(Token::Kind::TK_SEMICOLON, "';'");
    }
}

bool Parser::parameter(std::unique_ptr<Variable>* outParam) {
    Position pos = this->position(this->peek());
    Modifiers mods = this->modifiers();
    const Type* ty = this->type(&mods);
    if (!ty) {
        return false;
    }
    Token name;
    std::string_view nameText;
    Position namePos;
    if (this->checkIdentifier(&name)) {
        nameText = this->text(name);
        namePos = this->position(name);
    } else {
        namePos = this->rangeFrom(pos);
    }
    if (!this->parseArrayDimensions(pos, &ty)) {
        return false;
    }
    *outParam = Variable::Convert(fCompiler.context(), this->rangeFrom(pos), mods.fPosition,
                                  mods.fLayout, mods.fFlags, ty, namePos, nameText,
                                  VariableStorage::kParameter);
    return true;
}

int Parser::layoutInt() {
    if (!this->expect(Token::Kind::TK_EQ, "'='")) {
        return -1;
    }
    Token resultToken;
    if (!this->expect(Token::Kind::TK_INT_LITERAL, "a non-negative integer", &resultToken)) {
        return -1;
    }
    std::string_view frag = this->text(resultToken);
    int64_t val = 0;
    if (!skia_rs_sksl_parser_parse_int(reinterpret_cast<const uint8_t*>(frag.data()),
                                       frag.size(), &val)) {
        this->error(resultToken, "value in layout is too large: " + std::string(frag));
        return -1;
    }
    return static_cast<int>(val);
}

std::string_view Parser::layoutIdentifier() {
    if (!this->expect(Token::Kind::TK_EQ, "'='")) {
        return {};
    }
    Token resultToken;
    if (!this->expectIdentifier(&resultToken)) {
        return {};
    }
    return this->text(resultToken);
}

SkSL::Layout Parser::layout() {
    SkiaRsLayout rs{0, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1};
    if (this->checkNext(Token::Kind::TK_LAYOUT) && this->expect(Token::Kind::TK_LPAREN, "'('")) {
        for (;;) {
            Token t = this->nextToken();
            std::string_view txt = this->text(t);
            int32_t flag = 0;
            bool takesInt = false;
            if (!skia_rs_sksl_parser_lookup_layout_qualifier(
                        reinterpret_cast<const uint8_t*>(txt.data()), txt.size(),
                        &flag, &takesInt)) {
                this->error(t, "'" + std::string(txt) + "' is not a valid layout qualifier");
            } else {
                if (rs.flags & flag) {
                    this->error(t, "layout qualifier '" + std::string(txt) +
                                   "' appears more than once");
                }
                rs.flags |= flag;
                if (takesInt) {
                    skia_rs_sksl_parser_apply_layout_int(&rs, flag, this->layoutInt());
                }
            }
            if (this->checkNext(Token::Kind::TK_RPAREN)) {
                break;
            }
            if (!this->expect(Token::Kind::TK_COMMA, "','")) {
                break;
            }
        }
    }
    return to_cpp_layout(rs);
}

Modifiers Parser::modifiers() {
    int start = this->peek().fOffset;
    Layout l = this->layout();
    Token raw = this->nextRawToken();
    int end = raw.fOffset;
    if (!skia_rs_sksl_parser_is_whitespace_token(static_cast<int32_t>(raw.fKind))) {
        this->pushback(raw);
    }
    ModifierFlags flags = ModifierFlag::kNone;
    for (;;) {
        int32_t tokenFlagInt =
                skia_rs_sksl_parser_parse_modifier_token(static_cast<int32_t>(this->peek().fKind));
        if (tokenFlagInt == 0) {
            break;
        }
        ModifierFlags tokenFlag(static_cast<ModifierFlag>(tokenFlagInt));
        Token modifier = this->nextToken();
        if (ModifierFlags dup = (tokenFlag & flags)) {
            this->error(modifier, "'" + dup.description() + "' appears more than once");
        }
        flags |= tokenFlag;
        end = this->position(modifier).endOffset();
    }
    return Modifiers{Position::Range(start, end), l, flags};
}

std::unique_ptr<Statement> Parser::statementOrNop(Position pos, std::unique_ptr<Statement> stmt) {
    if (!stmt) {
        stmt = Nop::Make();
    }
    if (pos.valid() && !stmt->position().valid()) {
        stmt->setPosition(pos);
    }
    return stmt;
}

std::unique_ptr<Statement> Parser::statement(bool bracesIntroduceNewScope) {
    AutoDepth depth(this);
    if (!depth.increase()) {
        return nullptr;
    }
    switch (this->peek().fKind) {
        case Token::Kind::TK_IF:        return this->ifStatement();
        case Token::Kind::TK_FOR:       return this->forStatement();
        case Token::Kind::TK_DO:        return this->doStatement();
        case Token::Kind::TK_WHILE:     return this->whileStatement();
        case Token::Kind::TK_SWITCH:    return this->switchStatement();
        case Token::Kind::TK_RETURN:    return this->returnStatement();
        case Token::Kind::TK_BREAK:     return this->breakStatement();
        case Token::Kind::TK_CONTINUE:  return this->continueStatement();
        case Token::Kind::TK_DISCARD:   return this->discardStatement();
        case Token::Kind::TK_LBRACE:    return this->block(bracesIntroduceNewScope, nullptr);
        case Token::Kind::TK_SEMICOLON: this->nextToken(); return Nop::Make();
        case Token::Kind::TK_CONST:     return this->varDeclarations();
        case Token::Kind::TK_HIGHP:
        case Token::Kind::TK_MEDIUMP:
        case Token::Kind::TK_LOWP:
        case Token::Kind::TK_IDENTIFIER:
            return this->varDeclarationsOrExpressionStatement();
        default:
            return this->expressionStatement();
    }
}

const Type* Parser::findType(Position pos, Modifiers* mods, std::string_view name) {
    const Context& context = fCompiler.context();
    const Symbol* symbol = this->symbolTable()->find(name);
    if (!symbol) {
        this->error(pos, "no symbol named '" + std::string(name) + "'");
        return context.fTypes.fPoison.get();
    }
    if (!symbol->is<Type>()) {
        this->error(pos, "symbol '" + std::string(name) + "' is not a type");
        return context.fTypes.fPoison.get();
    }
    const Type* ty = &symbol->as<Type>();
    if (!context.fConfig->isBuiltinCode() && !TypeReference::VerifyType(context, ty, pos)) {
        return context.fTypes.fPoison.get();
    }
    Position qualifierRange = mods->fPosition;
    if (qualifierRange.startOffset() == qualifierRange.endOffset()) {
        qualifierRange = this->rangeFrom(qualifierRange);
    }
    return mods ? ty->applyQualifiers(context, &mods->fFlags, qualifierRange) : ty;
}

const Type* Parser::type(Modifiers* mods) {
    Token tyTok;
    if (!this->expect(Token::Kind::TK_IDENTIFIER, "a type", &tyTok)) {
        return nullptr;
    }
    if (!this->symbolTable()->isType(this->text(tyTok))) {
        this->error(tyTok, "no type named '" + std::string(this->text(tyTok)) + "'");
        return fCompiler.context().fTypes.fInvalid.get();
    }
    const Type* result = this->findType(this->position(tyTok), mods, this->text(tyTok));
    if (result->isInterfaceBlock()) {
        this->error(tyTok, "expected a type, found '" + std::string(this->text(tyTok)) + "'");
        return fCompiler.context().fTypes.fInvalid.get();
    }
    if (result->matches(*fCompiler.context().fTypes.fInvalid)) {
        this->error(tyTok, "invalid type");
        return result;
    }
    Token bracket;
    while (this->checkNext(Token::Kind::TK_LBRACKET, &bracket)) {
        if (this->checkNext(Token::Kind::TK_RBRACKET)) {
            if (this->allowUnsizedArrays()) {
                result = this->unsizedArrayType(result, this->rangeFrom(tyTok));
            } else {
                this->error(this->rangeFrom(bracket), "unsized arrays are not permitted here");
            }
        } else {
            SKSL_INT size;
            if (!this->arraySize(&size)) {
                return nullptr;
            }
            this->expect(Token::Kind::TK_RBRACKET, "']'");
            result = this->arrayType(result, size, this->rangeFrom(tyTok));
        }
    }
    return result;
}

bool Parser::interfaceBlock(const Modifiers& mods) {
    Token typeName;
    if (!this->expectIdentifier(&typeName)) {
        return false;
    }
    if (this->peek().fKind != Token::Kind::TK_LBRACE) {
        this->error(typeName, "no type named '" + std::string(this->text(typeName)) + "'");
        return false;
    }
    this->nextToken();
    TArray<Field> fields;
    while (!this->checkNext(Token::Kind::TK_RBRACE)) {
        Position fieldPos = this->position(this->peek());
        Modifiers fieldMods = this->modifiers();
        const Type* ty = this->type(&fieldMods);
        if (!ty) {
            return false;
        }
        do {
            Token fieldName;
            if (!this->expectIdentifier(&fieldName)) {
                return false;
            }
            const Type* actualType = ty;
            if (this->checkNext(Token::Kind::TK_LBRACKET)) {
                Token sizeTok = this->peek();
                if (sizeTok.fKind != Token::Kind::TK_RBRACKET) {
                    SKSL_INT size;
                    if (!this->arraySize(&size)) {
                        return false;
                    }
                    actualType = this->arrayType(actualType, size, this->position(typeName));
                } else if (this->allowUnsizedArrays()) {
                    actualType = this->unsizedArrayType(actualType, this->position(typeName));
                } else {
                    this->error(sizeTok, "unsized arrays are not permitted here");
                }
                this->expect(Token::Kind::TK_RBRACKET, "']'");
            }
            fields.push_back(Field(this->rangeFrom(fieldPos), fieldMods.fLayout, fieldMods.fFlags,
                                   this->text(fieldName), actualType));
        } while (this->checkNext(Token::Kind::TK_COMMA));
        if (!this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
            return false;
        }
    }
    std::string_view instanceName;
    Token instanceNameToken;
    SKSL_INT size = 0;
    if (this->checkIdentifier(&instanceNameToken)) {
        instanceName = this->text(instanceNameToken);
        if (this->checkNext(Token::Kind::TK_LBRACKET)) {
            if (!this->arraySize(&size)) {
                return false;
            }
            this->expect(Token::Kind::TK_RBRACKET, "']'");
        }
    }
    this->expect(Token::Kind::TK_SEMICOLON, "';'");
    if (std::unique_ptr<InterfaceBlock> ib = InterfaceBlock::Convert(
                fCompiler.context(), this->position(typeName), mods, this->text(typeName),
                std::move(fields), instanceName, size)) {
        fProgramElements.push_back(std::move(ib));
        return true;
    }
    return false;
}

std::unique_ptr<Statement> Parser::ifStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_IF, "'if'", &start) ||
        !this->expect(Token::Kind::TK_LPAREN, "'('")) {
        return nullptr;
    }
    std::unique_ptr<Expression> test = this->expression();
    if (!test || !this->expect(Token::Kind::TK_RPAREN, "')'")) {
        return nullptr;
    }
    std::unique_ptr<Statement> ifTrue = this->statement();
    if (!ifTrue) {
        return nullptr;
    }
    std::unique_ptr<Statement> ifFalse;
    if (this->checkNext(Token::Kind::TK_ELSE)) {
        ifFalse = this->statement();
        if (!ifFalse) {
            return nullptr;
        }
    }
    Position pos = this->rangeFrom(start);
    return this->statementOrNop(pos, IfStatement::Convert(fCompiler.context(), pos, std::move(test),
                                                          std::move(ifTrue), std::move(ifFalse)));
}

std::unique_ptr<Statement> Parser::doStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_DO, "'do'", &start)) {
        return nullptr;
    }
    std::unique_ptr<Statement> stmt = this->statement();
    if (!stmt || !this->expect(Token::Kind::TK_WHILE, "'while'") ||
        !this->expect(Token::Kind::TK_LPAREN, "'('")) {
        return nullptr;
    }
    std::unique_ptr<Expression> test = this->expression();
    if (!test || !this->expect(Token::Kind::TK_RPAREN, "')'") ||
        !this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    Position pos = this->rangeFrom(start);
    return this->statementOrNop(pos, DoStatement::Convert(fCompiler.context(), pos,
                                                          std::move(stmt), std::move(test)));
}

std::unique_ptr<Statement> Parser::whileStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_WHILE, "'while'", &start) ||
        !this->expect(Token::Kind::TK_LPAREN, "'('")) {
        return nullptr;
    }
    std::unique_ptr<Expression> test = this->expression();
    if (!test || !this->expect(Token::Kind::TK_RPAREN, "')'")) {
        return nullptr;
    }
    std::unique_ptr<Statement> stmt = this->statement();
    if (!stmt) {
        return nullptr;
    }
    Position pos = this->rangeFrom(start);
    return this->statementOrNop(pos, ForStatement::ConvertWhile(fCompiler.context(), pos,
                                                                std::move(test), std::move(stmt)));
}

bool Parser::switchCaseBody(ExpressionArray* values,
                            StatementArray* caseBlocks,
                            std::unique_ptr<Expression> caseValue) {
    if (!this->expect(Token::Kind::TK_COLON, "':'")) {
        return false;
    }
    StatementArray stmts;
    while (this->peek().fKind != Token::Kind::TK_RBRACE &&
           this->peek().fKind != Token::Kind::TK_CASE &&
           this->peek().fKind != Token::Kind::TK_DEFAULT) {
        std::unique_ptr<Statement> s = this->statement();
        if (!s) {
            return false;
        }
        stmts.push_back(std::move(s));
    }
    values->push_back(std::move(caseValue));
    caseBlocks->push_back(Block::Make(Position(), std::move(stmts), Block::Kind::kUnbracedBlock));
    return true;
}

bool Parser::switchCase(ExpressionArray* values, StatementArray* caseBlocks) {
    Token start;
    if (!this->expect(Token::Kind::TK_CASE, "'case'", &start)) {
        return false;
    }
    std::unique_ptr<Expression> caseValue = this->expression();
    if (!caseValue) {
        return false;
    }
    return this->switchCaseBody(values, caseBlocks, std::move(caseValue));
}

std::unique_ptr<Statement> Parser::switchStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_SWITCH, "'switch'", &start) ||
        !this->expect(Token::Kind::TK_LPAREN, "'('")) {
        return nullptr;
    }
    std::unique_ptr<Expression> value = this->expression();
    if (!value || !this->expect(Token::Kind::TK_RPAREN, "')'") ||
        !this->expect(Token::Kind::TK_LBRACE, "'{'")) {
        return nullptr;
    }
    std::unique_ptr<SymbolTable> symbolTable;
    ExpressionArray values;
    StatementArray caseBlocks;
    {
        AutoSymbolTable symbols(this, &symbolTable);
        while (this->peek().fKind == Token::Kind::TK_CASE) {
            if (!this->switchCase(&values, &caseBlocks)) {
                return nullptr;
            }
        }
        if (this->checkNext(Token::Kind::TK_DEFAULT)) {
            if (!this->switchCaseBody(&values, &caseBlocks, nullptr)) {
                return nullptr;
            }
        }
        if (!this->expect(Token::Kind::TK_RBRACE, "'}'")) {
            return nullptr;
        }
    }
    Position pos = this->rangeFrom(start);
    return this->statementOrNop(pos, SwitchStatement::Convert(fCompiler.context(), pos,
                                                              std::move(value), std::move(values),
                                                              std::move(caseBlocks),
                                                              std::move(symbolTable)));
}

std::unique_ptr<Statement> Parser::forStatement() {
    Token start, lparen;
    if (!this->expect(Token::Kind::TK_FOR, "'for'", &start) ||
        !this->expect(Token::Kind::TK_LPAREN, "'('", &lparen)) {
        return nullptr;
    }
    std::unique_ptr<SymbolTable> symbolTable;
    std::unique_ptr<Statement> initializer, stmt;
    std::unique_ptr<Expression> test, next;
    int firstSemicolonOffset;
    Token secondSemicolon, rparen;
    {
        AutoSymbolTable symbols(this, &symbolTable);
        if (this->peek().fKind == Token::Kind::TK_SEMICOLON) {
            firstSemicolonOffset = this->nextToken().fOffset;
        } else {
            initializer = this->varDeclarationsOrExpressionStatement();
            if (!initializer) {
                return nullptr;
            }
            firstSemicolonOffset = fLexer.getCheckpoint().fOffset - 1;
        }
        if (this->peek().fKind != Token::Kind::TK_SEMICOLON) {
            test = this->expression();
            if (!test) {
                return nullptr;
            }
        }
        if (!this->expect(Token::Kind::TK_SEMICOLON, "';'", &secondSemicolon)) {
            return nullptr;
        }
        if (this->peek().fKind != Token::Kind::TK_RPAREN) {
            next = this->expression();
            if (!next) {
                return nullptr;
            }
        }
        if (!this->expect(Token::Kind::TK_RPAREN, "')'", &rparen)) {
            return nullptr;
        }
        stmt = this->statement(/*bracesIntroduceNewScope=*/false);
        if (!stmt) {
            return nullptr;
        }
    }
    Position pos = this->rangeFrom(start);
    ForLoopPositions loopPositions{
            to_cpp_pos(skia_rs_sksl_parser_range_of_at_least_one_char(
                    lparen.fOffset + 1, firstSemicolonOffset)),
            to_cpp_pos(skia_rs_sksl_parser_range_of_at_least_one_char(
                    firstSemicolonOffset + 1, secondSemicolon.fOffset)),
            to_cpp_pos(skia_rs_sksl_parser_range_of_at_least_one_char(
                    secondSemicolon.fOffset + 1, rparen.fOffset)),
    };
    return this->statementOrNop(pos, ForStatement::Convert(fCompiler.context(), pos, loopPositions,
                                                           std::move(initializer), std::move(test),
                                                           std::move(next), std::move(stmt),
                                                           std::move(symbolTable)));
}

std::unique_ptr<Statement> Parser::returnStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_RETURN, "'return'", &start)) {
        return nullptr;
    }
    std::unique_ptr<Expression> expr;
    if (this->peek().fKind != Token::Kind::TK_SEMICOLON) {
        expr = this->expression();
        if (!expr) {
            return nullptr;
        }
    }
    if (!this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    return ReturnStatement::Make(this->rangeFrom(start), std::move(expr));
}

std::unique_ptr<Statement> Parser::breakStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_BREAK, "'break'", &start) ||
        !this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    return BreakStatement::Make(this->position(start));
}

std::unique_ptr<Statement> Parser::continueStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_CONTINUE, "'continue'", &start) ||
        !this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    return ContinueStatement::Make(this->position(start));
}

std::unique_ptr<Statement> Parser::discardStatement() {
    Token start;
    if (!this->expect(Token::Kind::TK_DISCARD, "'discard'", &start) ||
        !this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    Position pos = this->position(start);
    return this->statementOrNop(pos, DiscardStatement::Convert(fCompiler.context(), pos));
}

std::unique_ptr<Statement> Parser::block(bool introduceNewScope,
                                         std::unique_ptr<SymbolTable>* adoptExistingSymbolTable) {
    SkASSERT(!(introduceNewScope && adoptExistingSymbolTable));
    AutoDepth depth(this);
    Token start;
    if (!this->expect(Token::Kind::TK_LBRACE, "'{'", &start) || !depth.increase()) {
        return nullptr;
    }
    std::unique_ptr<SymbolTable> newSymbolTable;
    std::unique_ptr<SymbolTable>* symTabToUse =
            adoptExistingSymbolTable ? adoptExistingSymbolTable : &newSymbolTable;
    StatementArray stmts;
    {
        AutoSymbolTable symbols(this, symTabToUse, introduceNewScope);
        for (;;) {
            Token::Kind kind = this->peek().fKind;
            if (kind == Token::Kind::TK_RBRACE) {
                this->nextToken();
                break;
            }
            if (kind == Token::Kind::TK_END_OF_FILE) {
                this->error(this->peek(), "expected '}', but found end of file");
                return nullptr;
            }
            if (std::unique_ptr<Statement> s = this->statement()) {
                stmts.push_back(std::move(s));
            }
            if (fEncounteredFatalError) {
                return nullptr;
            }
        }
    }
    return Block::MakeBlock(this->rangeFrom(start), std::move(stmts), Block::Kind::kBracedScope,
                            std::move(*symTabToUse));
}

std::unique_ptr<Statement> Parser::expressionStatement() {
    std::unique_ptr<Expression> expr = this->expression();
    if (!expr || !this->expect(Token::Kind::TK_SEMICOLON, "';'")) {
        return nullptr;
    }
    Position pos = expr->position();
    return this->statementOrNop(pos, ExpressionStatement::Convert(fCompiler.context(),
                                                                  std::move(expr)));
}

std::unique_ptr<Expression> Parser::poison(Position pos) {
    return Poison::Make(pos, fCompiler.context());
}

std::unique_ptr<Expression> Parser::expressionOrPoison(Position pos,
                                                       std::unique_ptr<Expression> expr) {
    if (!expr) {
        expr = this->poison(pos);
    }
    SkASSERTF(!pos.valid() || expr->position() == pos,
              "expected expression position (%d-%d), but received (%d-%d)",
              pos.startOffset(), pos.endOffset(),
              expr->position().startOffset(), expr->position().endOffset());
    return expr;
}

bool Parser::operatorRight(Parser::AutoDepth& depth,
                           Operator::Kind op,
                           BinaryParseFn rightFn,
                           std::unique_ptr<Expression>& expr) {
    this->nextToken();
    if (!depth.increase()) {
        return false;
    }
    std::unique_ptr<Expression> right = (this->*rightFn)();
    if (!right) {
        return false;
    }
    Position pos = expr->position().rangeThrough(right->position());
    expr = this->expressionOrPoison(pos, BinaryExpression::Convert(fCompiler.context(), pos,
                                                                   std::move(expr), op,
                                                                   std::move(right)));
    return true;
}

std::unique_ptr<Expression> Parser::expression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->assignmentExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_COMMA) {
        if (!this->operatorRight(depth, Operator::Kind::COMMA, &Parser::assignmentExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::assignmentExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->ternaryExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        uint8_t opByte = 0;
        if (!skia_rs_sksl_parser_assignment_op_for_token(
                    static_cast<int32_t>(this->peek().fKind), &opByte)) {
            return result;
        }
        if (!this->operatorRight(depth, static_cast<Operator::Kind>(opByte),
                                 &Parser::assignmentExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::ternaryExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> base = this->logicalOrExpression();
    if (!base || !this->checkNext(Token::Kind::TK_QUESTION)) {
        return base;
    }
    if (!depth.increase()) {
        return nullptr;
    }
    std::unique_ptr<Expression> trueExpr = this->expression();
    if (!trueExpr || !this->expect(Token::Kind::TK_COLON, "':'")) {
        return nullptr;
    }
    std::unique_ptr<Expression> falseExpr = this->assignmentExpression();
    if (!falseExpr) {
        return nullptr;
    }
    Position pos = base->position().rangeThrough(falseExpr->position());
    return this->expressionOrPoison(pos, TernaryExpression::Convert(fCompiler.context(), pos,
                                                                    std::move(base),
                                                                    std::move(trueExpr),
                                                                    std::move(falseExpr)));
}

std::unique_ptr<Expression> Parser::logicalOrExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->logicalXorExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_LOGICALOR) {
        if (!this->operatorRight(depth, Operator::Kind::LOGICALOR, &Parser::logicalXorExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::logicalXorExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->logicalAndExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_LOGICALXOR) {
        if (!this->operatorRight(depth, Operator::Kind::LOGICALXOR, &Parser::logicalAndExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::logicalAndExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->bitwiseOrExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_LOGICALAND) {
        if (!this->operatorRight(depth, Operator::Kind::LOGICALAND, &Parser::bitwiseOrExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::bitwiseOrExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->bitwiseXorExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_BITWISEOR) {
        if (!this->operatorRight(depth, Operator::Kind::BITWISEOR, &Parser::bitwiseXorExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::bitwiseXorExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->bitwiseAndExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_BITWISEXOR) {
        if (!this->operatorRight(depth, Operator::Kind::BITWISEXOR, &Parser::bitwiseAndExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::bitwiseAndExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->equalityExpression();
    if (!result) {
        return nullptr;
    }
    while (this->peek().fKind == Token::Kind::TK_BITWISEAND) {
        if (!this->operatorRight(depth, Operator::Kind::BITWISEAND, &Parser::equalityExpression,
                                 result)) {
            return nullptr;
        }
    }
    return result;
}

std::unique_ptr<Expression> Parser::equalityExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->relationalExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Operator::Kind op;
        switch (this->peek().fKind) {
            case Token::Kind::TK_EQEQ: op = Operator::Kind::EQEQ; break;
            case Token::Kind::TK_NEQ:  op = Operator::Kind::NEQ;  break;
            default:                   return result;
        }
        if (!this->operatorRight(depth, op, &Parser::relationalExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::relationalExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->shiftExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Operator::Kind op;
        switch (this->peek().fKind) {
            case Token::Kind::TK_LT:   op = Operator::Kind::LT;   break;
            case Token::Kind::TK_GT:   op = Operator::Kind::GT;   break;
            case Token::Kind::TK_LTEQ: op = Operator::Kind::LTEQ; break;
            case Token::Kind::TK_GTEQ: op = Operator::Kind::GTEQ; break;
            default:                   return result;
        }
        if (!this->operatorRight(depth, op, &Parser::shiftExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::shiftExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->additiveExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Operator::Kind op;
        switch (this->peek().fKind) {
            case Token::Kind::TK_SHL: op = Operator::Kind::SHL; break;
            case Token::Kind::TK_SHR: op = Operator::Kind::SHR; break;
            default:                  return result;
        }
        if (!this->operatorRight(depth, op, &Parser::additiveExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::additiveExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->multiplicativeExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Operator::Kind op;
        switch (this->peek().fKind) {
            case Token::Kind::TK_PLUS:  op = Operator::Kind::PLUS;  break;
            case Token::Kind::TK_MINUS: op = Operator::Kind::MINUS; break;
            default:                    return result;
        }
        if (!this->operatorRight(depth, op, &Parser::multiplicativeExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::multiplicativeExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->unaryExpression();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Operator::Kind op;
        switch (this->peek().fKind) {
            case Token::Kind::TK_STAR:    op = Operator::Kind::STAR;    break;
            case Token::Kind::TK_SLASH:   op = Operator::Kind::SLASH;   break;
            case Token::Kind::TK_PERCENT: op = Operator::Kind::PERCENT; break;
            default:                      return result;
        }
        if (!this->operatorRight(depth, op, &Parser::unaryExpression, result)) {
            return nullptr;
        }
    }
}

std::unique_ptr<Expression> Parser::unaryExpression() {
    AutoDepth depth(this);
    Token start = this->peek();
    uint8_t opByte = 0;
    if (!skia_rs_sksl_parser_unary_op_for_token(static_cast<int32_t>(start.fKind), &opByte)) {
        return this->postfixExpression();
    }
    this->nextToken();
    if (!depth.increase()) {
        return nullptr;
    }
    std::unique_ptr<Expression> expr = this->unaryExpression();
    if (!expr) {
        return nullptr;
    }
    Position pos = Position::Range(start.fOffset, expr->position().endOffset());
    return this->expressionOrPoison(pos, PrefixExpression::Convert(
            fCompiler.context(), pos, static_cast<Operator::Kind>(opByte), std::move(expr)));
}

std::unique_ptr<Expression> Parser::postfixExpression() {
    AutoDepth depth(this);
    std::unique_ptr<Expression> result = this->term();
    if (!result) {
        return nullptr;
    }
    for (;;) {
        Token t = this->peek();
        switch (t.fKind) {
            case Token::Kind::TK_FLOAT_LITERAL:
                if (this->text(t)[0] != '.') {
                    return result;
                }
                [[fallthrough]];
            case Token::Kind::TK_LBRACKET:
            case Token::Kind::TK_DOT:
            case Token::Kind::TK_LPAREN:
            case Token::Kind::TK_PLUSPLUS:
            case Token::Kind::TK_MINUSMINUS:
                if (!depth.increase()) {
                    return nullptr;
                }
                result = this->suffix(std::move(result));
                if (!result) {
                    return nullptr;
                }
                break;
            default:
                return result;
        }
    }
}

std::unique_ptr<Expression> Parser::swizzle(Position pos,
                                            std::unique_ptr<Expression> base,
                                            std::string_view swizzleMask,
                                            Position maskPos) {
    SkASSERT(!swizzleMask.empty());
    if (!base->type().isVector() && !base->type().isScalar()) {
        return this->expressionOrPoison(pos, FieldAccess::Convert(fCompiler.context(), pos,
                                                                  std::move(base), swizzleMask));
    }
    return this->expressionOrPoison(pos, Swizzle::Convert(fCompiler.context(), pos, maskPos,
                                                          std::move(base), swizzleMask));
}

std::unique_ptr<Expression> Parser::call(Position pos,
                                         std::unique_ptr<Expression> base,
                                         ExpressionArray args) {
    return this->expressionOrPoison(pos, FunctionCall::Convert(fCompiler.context(), pos,
                                                               std::move(base), std::move(args)));
}

std::unique_ptr<Expression> Parser::suffix(std::unique_ptr<Expression> base) {
    AutoDepth depth(this);
    Token next = this->nextToken();
    if (!depth.increase()) {
        return nullptr;
    }
    switch (next.fKind) {
        case Token::Kind::TK_LBRACKET: {
            if (this->checkNext(Token::Kind::TK_RBRACKET)) {
                this->error(this->rangeFrom(next), "missing index in '[]'");
                return this->poison(this->rangeFrom(base->position()));
            }
            std::unique_ptr<Expression> index = this->expression();
            if (!index) {
                return nullptr;
            }
            this->expect(Token::Kind::TK_RBRACKET, "']' to complete array access expression");
            Position pos = this->rangeFrom(base->position());
            return this->expressionOrPoison(pos, IndexExpression::Convert(fCompiler.context(), pos,
                                                                          std::move(base),
                                                                          std::move(index)));
        }
        case Token::Kind::TK_DOT: {
            std::string_view txt;
            if (this->identifier(&txt)) {
                Position pos = this->rangeFrom(base->position());
                return this->swizzle(pos, std::move(base), txt,
                                     this->rangeFrom(this->position(next).after()));
            }
            [[fallthrough]];
        }
        case Token::Kind::TK_FLOAT_LITERAL: {
            std::string_view field = this->text(next);
            SkASSERT(field[0] == '.');
            field.remove_prefix(1);
            Position pos = this->rangeFrom(base->position());
            Position start = this->position(next);
            start = Position::Range(start.startOffset() + 1, start.endOffset());
            Position maskPos = this->rangeFrom(start);
            Token id = this->nextRawToken();
            if (id.fKind == Token::Kind::TK_IDENTIFIER) {
                pos = this->rangeFrom(base->position());
                maskPos = this->rangeFrom(start);
                return this->swizzle(pos, std::move(base),
                                     std::string(field) + std::string(this->text(id)), maskPos);
            }
            if (field.empty()) {
                this->error(pos, "expected field name or swizzle mask after '.'");
                return this->poison(pos);
            }
            this->pushback(id);
            return this->swizzle(pos, std::move(base), field, maskPos);
        }
        case Token::Kind::TK_LPAREN: {
            ExpressionArray args;
            if (this->peek().fKind != Token::Kind::TK_RPAREN) {
                for (;;) {
                    std::unique_ptr<Expression> expr = this->assignmentExpression();
                    if (!expr) {
                        return nullptr;
                    }
                    args.push_back(std::move(expr));
                    if (!this->checkNext(Token::Kind::TK_COMMA)) {
                        break;
                    }
                }
            }
            this->expect(Token::Kind::TK_RPAREN, "')' to complete function arguments");
            Position pos = this->rangeFrom(base->position());
            return this->call(pos, std::move(base), std::move(args));
        }
        case Token::Kind::TK_PLUSPLUS:
        case Token::Kind::TK_MINUSMINUS: {
            Operator::Kind op = (next.fKind == Token::Kind::TK_PLUSPLUS)
                                        ? Operator::Kind::PLUSPLUS
                                        : Operator::Kind::MINUSMINUS;
            Position pos = this->rangeFrom(base->position());
            return this->expressionOrPoison(pos, PostfixExpression::Convert(fCompiler.context(),
                                                                            pos, std::move(base),
                                                                            op));
        }
        default:
            this->error(next, "expected expression suffix, but found '" +
                              std::string(this->text(next)) + "'");
            return nullptr;
    }
}

std::unique_ptr<Expression> Parser::term() {
    AutoDepth depth(this);
    Token t = this->peek();
    switch (t.fKind) {
        case Token::Kind::TK_IDENTIFIER: {
            std::string_view txt;
            if (this->identifier(&txt)) {
                Position pos = this->position(t);
                return this->expressionOrPoison(
                        pos, this->symbolTable()->instantiateSymbolRef(fCompiler.context(), txt,
                                                                       pos));
            }
            break;
        }
        case Token::Kind::TK_INT_LITERAL: {
            SKSL_INT i;
            if (!this->intLiteral(&i)) {
                i = 0;
            }
            Position pos = this->position(t);
            return this->expressionOrPoison(pos, Literal::MakeInt(fCompiler.context(), pos, i));
        }
        case Token::Kind::TK_FLOAT_LITERAL: {
            SKSL_FLOAT f;
            if (!this->floatLiteral(&f)) {
                f = 0.0f;
            }
            Position pos = this->position(t);
            return this->expressionOrPoison(pos, Literal::MakeFloat(fCompiler.context(), pos, f));
        }
        case Token::Kind::TK_TRUE_LITERAL:
        case Token::Kind::TK_FALSE_LITERAL: {
            bool b;
            SkAssertResult(this->boolLiteral(&b));
            Position pos = this->position(t);
            return this->expressionOrPoison(pos, Literal::MakeBool(fCompiler.context(), pos, b));
        }
        case Token::Kind::TK_LPAREN: {
            this->nextToken();
            if (!depth.increase()) {
                return nullptr;
            }
            std::unique_ptr<Expression> result = this->expression();
            if (result) {
                this->expect(Token::Kind::TK_RPAREN, "')' to complete expression");
                result->setPosition(this->rangeFrom(this->position(t)));
                return result;
            }
            break;
        }
        default:
            this->nextToken();
            this->error(t, "expected expression, but found '" + std::string(this->text(t)) + "'");
            fEncounteredFatalError = true;
            break;
    }
    return nullptr;
}

bool Parser::intLiteral(SKSL_INT* dest) {
    Token t;
    if (!this->expect(Token::Kind::TK_INT_LITERAL, "integer literal", &t)) {
        return false;
    }
    std::string_view s = this->text(t);
    int64_t val = 0;
    if (!skia_rs_sksl_parser_parse_int(reinterpret_cast<const uint8_t*>(s.data()), s.size(),
                                       &val)) {
        this->error(t, "integer is too large: " + std::string(s));
        return false;
    }
    *dest = val;
    return true;
}

bool Parser::floatLiteral(SKSL_FLOAT* dest) {
    Token t;
    if (!this->expect(Token::Kind::TK_FLOAT_LITERAL, "float literal", &t)) {
        return false;
    }
    std::string_view s = this->text(t);
    if (!skia_rs_sksl_parser_parse_float(reinterpret_cast<const uint8_t*>(s.data()), s.size(),
                                         dest)) {
        this->error(t, "floating-point value is too large: " + std::string(s));
        return false;
    }
    return true;
}

bool Parser::boolLiteral(bool* dest) {
    Token t = this->nextToken();
    switch (t.fKind) {
        case Token::Kind::TK_TRUE_LITERAL:  *dest = true;  return true;
        case Token::Kind::TK_FALSE_LITERAL: *dest = false; return true;
        default:
            this->error(t, "expected 'true' or 'false', but found '" +
                           std::string(this->text(t)) + "'");
            return false;
    }
}

bool Parser::identifier(std::string_view* dest) {
    Token t;
    if (this->expect(Token::Kind::TK_IDENTIFIER, "identifier", &t)) {
        *dest = this->text(t);
        return true;
    }
    return false;
}

}  // namespace SkSL
