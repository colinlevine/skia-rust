/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Rust bridge replacing 15 SkSL IR type/layout/modifier/symbol/variable/program files
// (Phase 3 Module P3.2):
//   SkSLLayout.cpp, SkSLModifierFlags.cpp, SkSLModifiersDeclaration.cpp, SkSLExtension.cpp,
//   SkSLSetting.cpp, SkSLSymbol.cpp, SkSLSymbolTable.cpp, SkSLType.cpp, SkSLTypeReference.cpp,
//   SkSLStructDefinition.cpp, SkSLInterfaceBlock.cpp, SkSLVariable.cpp,
//   SkSLVariableReference.cpp, SkSLVarDeclarations.cpp, SkSLProgram.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/partition_alloc/raw_ref.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLMangler.h"
#include "src/sksl/SkSLPool.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompoundCast.h"
#include "src/sksl/ir/SkSLConstructorScalarCast.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExtension.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLFieldSymbol.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionReference.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiers.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLTypeReference.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct SkiaRsSkSLIRString {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

using SkiaRsSkSLIRErrorCb = void (*)(void*, int32_t, size_t, const uint8_t*, size_t);

struct SkiaRsSkSLLayout {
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

struct SkiaRsSkSLCoercionCost {
    int32_t normal_cost;
    int32_t narrowing_cost;
    bool impossible;
};

struct SkiaRsSkSLCoercionTypeDesc {
    int8_t type_kind;
    bool is_vector;
    bool is_matrix;
    bool is_array;
    bool is_literal;
    int8_t number_kind;
    int32_t priority;
    int32_t columns;
    int32_t rows;
};

struct SkiaRsSkSLStructFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t modifier_flags;
    int32_t layout_flags;
    bool is_void;
    bool is_opaque;
    bool is_atomic;
    bool is_or_contains_bool;
    bool is_or_contains_unsized_array;
    size_t slot_count;
    int32_t nesting_depth;
    const uint8_t* type_display_ptr;
    size_t type_display_len;
};

struct SkiaRsSkSLStructFieldFormatDesc {
    SkiaRsSkSLLayout layout;
    int32_t modifier_flags;
    const uint8_t* type_desc_ptr;
    size_t type_desc_len;
    const uint8_t* field_name_ptr;
    size_t field_name_len;
};

struct SkiaRsSkSLVarDeclCheckInput {
    int8_t program_kind;
    bool is_builtin_code;
    SkiaRsSkSLLayout layout;
    int32_t modifier_flags;
    int8_t storage;
    bool type_is_unsized_array;
    int8_t base_type_kind;
    const uint8_t* base_display_ptr;
    size_t base_display_len;
    bool base_is_scalar;
    bool base_is_vector;
    bool base_is_matrix;
    bool base_is_struct;
    bool base_is_interface_block;
    bool base_is_opaque;
    bool base_is_atomic;
    bool base_is_or_contains_atomic;
    bool base_is_effect_child;
    bool base_is_storage_texture;
    bool base_is_read_only_texture;
    int32_t base_columns;
    int32_t base_rows;
    bool base_component_is_opaque;
    bool base_component_is_atomic;
    int8_t base_component_number_kind;
    int32_t base_component_bit_width;
    bool base_allowed_in_uniform;
    bool base_uniform_error_pos_valid;
};

// ============================================================================
// Mandatory compile-time static_asserts verifying FFI ABI & enum discriminants
// ============================================================================

// Layout struct layout & LayoutFlag discriminants
static_assert(sizeof(SkSL::Layout) == sizeof(SkiaRsSkSLLayout));
static_assert(offsetof(SkSL::Layout, fFlags) == offsetof(SkiaRsSkSLLayout, flags));
static_assert(offsetof(SkSL::Layout, fLocation) == offsetof(SkiaRsSkSLLayout, location));
static_assert(offsetof(SkSL::Layout, fOffset) == offsetof(SkiaRsSkSLLayout, offset));
static_assert(offsetof(SkSL::Layout, fBinding) == offsetof(SkiaRsSkSLLayout, binding));
static_assert(offsetof(SkSL::Layout, fTexture) == offsetof(SkiaRsSkSLLayout, texture));
static_assert(offsetof(SkSL::Layout, fSampler) == offsetof(SkiaRsSkSLLayout, sampler));
static_assert(offsetof(SkSL::Layout, fIndex) == offsetof(SkiaRsSkSLLayout, index));
static_assert(offsetof(SkSL::Layout, fSet) == offsetof(SkiaRsSkSLLayout, set));
static_assert(offsetof(SkSL::Layout, fBuiltin) == offsetof(SkiaRsSkSLLayout, builtin));
static_assert(offsetof(SkSL::Layout, fInputAttachmentIndex) ==
              offsetof(SkiaRsSkSLLayout, input_attachment_index));
static_assert(offsetof(SkSL::Layout, fLocalSizeX) == offsetof(SkiaRsSkSLLayout, local_size_x));
static_assert(offsetof(SkSL::Layout, fLocalSizeY) == offsetof(SkiaRsSkSLLayout, local_size_y));
static_assert(offsetof(SkSL::Layout, fLocalSizeZ) == offsetof(SkiaRsSkSLLayout, local_size_z));

static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kAll) == ~0);
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kOriginUpperLeft) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kPushConstant) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBlendSupportAllEquations) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kColor) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocation) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kOffset) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBinding) == (1 << 6));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kTexture) == (1 << 7));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kSampler) == (1 << 8));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kIndex) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kSet) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBuiltin) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kInputAttachmentIndex) == (1 << 12));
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

// CoercionCost struct layout
static_assert(sizeof(SkSL::CoercionCost) == sizeof(SkiaRsSkSLCoercionCost));
static_assert(offsetof(SkSL::CoercionCost, fNormalCost) ==
              offsetof(SkiaRsSkSLCoercionCost, normal_cost));
static_assert(offsetof(SkSL::CoercionCost, fNarrowingCost) ==
              offsetof(SkiaRsSkSLCoercionCost, narrowing_cost));
static_assert(offsetof(SkSL::CoercionCost, fImpossible) ==
              offsetof(SkiaRsSkSLCoercionCost, impossible));

// Type::TypeKind, Type::NumberKind, Type::TextureAccess discriminants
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

static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kSample) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kRead) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kReadWrite) == 3);

static_assert(SkSL::Type::kUnsizedArray == -1);
static_assert(SkSL::kVariableSlotLimit == 100000);

// ProgramKind discriminants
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

// IRNode kind discriminants
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kExtension) == 0);
static_assert(static_cast<int32_t>(SkSL::ProgramElementKind::kStructDefinition) == 6);
static_assert(static_cast<int32_t>(SkSL::SymbolKind::kExternal) == 7);
static_assert(static_cast<int32_t>(SkSL::SymbolKind::kField) == 8);
static_assert(static_cast<int32_t>(SkSL::SymbolKind::kFunctionDeclaration) == 9);
static_assert(static_cast<int32_t>(SkSL::SymbolKind::kType) == 10);
static_assert(static_cast<int32_t>(SkSL::SymbolKind::kVariable) == 11);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kBlock) == 12);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kVarDeclaration) == 24);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kBinary) == 25);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kVariableReference) == 50);

// VariableStorage & VariableRefKind discriminants
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kParameter) == 3);

static_assert(static_cast<int8_t>(SkSL::VariableReference::RefKind::kRead) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableReference::RefKind::kWrite) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableReference::RefKind::kReadWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableReference::RefKind::kPointer) == 3);

// ProgramInterface::RTFlip discriminants
static_assert(SkSL::ProgramInterface::kRTFlip_None == 0);
static_assert(SkSL::ProgramInterface::kRTFlip_FragCoord == 1);
static_assert(SkSL::ProgramInterface::kRTFlip_Clockwise == 2);
static_assert(SkSL::ProgramInterface::kRTFlip_Derivative == 4);

extern "C" {
void skia_rs_sksl_ir_free_string(SkiaRsSkSLIRString s);

SkiaRsSkSLIRString skia_rs_sksl_ir_layout_padded_description(const SkiaRsSkSLLayout* layout);
SkiaRsSkSLIRString skia_rs_sksl_ir_layout_description(const SkiaRsSkSLLayout* layout);
bool skia_rs_sksl_ir_layout_check_permitted(const SkiaRsSkSLLayout* layout,
                                            int32_t permitted_flags,
                                            SkiaRsSkSLIRErrorCb err_cb,
                                            void* err_ctx);
bool skia_rs_sksl_ir_layout_equals(const SkiaRsSkSLLayout* a, const SkiaRsSkSLLayout* b);

SkiaRsSkSLIRString skia_rs_sksl_ir_modifier_flags_padded_description(int32_t flags);
SkiaRsSkSLIRString skia_rs_sksl_ir_modifier_flags_description(int32_t flags);
bool skia_rs_sksl_ir_modifier_flags_check_permitted(int32_t flags,
                                                    int32_t permitted,
                                                    SkiaRsSkSLIRErrorCb err_cb,
                                                    void* err_ctx);

SkiaRsSkSLCoercionCost skia_rs_sksl_ir_type_scalar_coercion_cost(bool src_is_literal,
                                                                 int8_t src_num_kind,
                                                                 int32_t src_priority,
                                                                 int8_t dst_num_kind,
                                                                 int32_t dst_priority);
bool skia_rs_sksl_ir_type_can_coerce_compound(const SkiaRsSkSLCoercionTypeDesc* src,
                                              const SkiaRsSkSLCoercionTypeDesc* dst);
SkiaRsSkSLCoercionCost skia_rs_sksl_ir_type_generic_coercion_cost(bool found, size_t index);
double skia_rs_sksl_ir_type_scalar_min_value(int8_t num_kind, int32_t bit_width);
double skia_rs_sksl_ir_type_scalar_max_value(int8_t num_kind, int32_t bit_width);
SkiaRsSkSLIRString skia_rs_sksl_ir_type_get_array_name(const uint8_t* name_ptr,
                                                       size_t name_len,
                                                       int32_t array_size);
bool skia_rs_sksl_ir_type_check_out_of_range_literal(int8_t num_kind,
                                                     int32_t bit_width,
                                                     double value,
                                                     const uint8_t* display_ptr,
                                                     size_t display_len,
                                                     SkiaRsSkSLIRErrorCb err_cb,
                                                     void* err_ctx);
bool skia_rs_sksl_ir_type_check_usable_in_array(bool is_array,
                                                bool is_void,
                                                bool is_opaque,
                                                bool is_atomic,
                                                const uint8_t* name_ptr,
                                                size_t name_len,
                                                SkiaRsSkSLIRErrorCb err_cb,
                                                void* err_ctx);
int64_t skia_rs_sksl_ir_type_validate_array_size(bool is_array,
                                                 bool is_void,
                                                 bool is_opaque,
                                                 bool is_atomic,
                                                 const uint8_t* name_ptr,
                                                 size_t name_len,
                                                 int64_t size,
                                                 bool is_or_contains_unsized_array,
                                                 size_t slot_count,
                                                 SkiaRsSkSLIRErrorCb err_cb,
                                                 void* err_ctx);
int32_t skia_rs_sksl_ir_type_apply_precision_qualifiers(int8_t program_kind,
                                                        int32_t* modifier_flags,
                                                        bool component_high_precision,
                                                        int8_t component_num_kind,
                                                        const uint8_t* display_ptr,
                                                        size_t display_len,
                                                        SkiaRsSkSLIRErrorCb err_cb,
                                                        void* err_ctx);
int32_t skia_rs_sksl_ir_type_apply_access_qualifiers(bool is_texture2d,
                                                     int32_t* modifier_flags,
                                                     const uint8_t* display_ptr,
                                                     size_t display_len,
                                                     SkiaRsSkSLIRErrorCb err_cb,
                                                     void* err_ctx);
int32_t skia_rs_sksl_ir_type_validate_struct(const uint8_t* struct_name_ptr,
                                             size_t struct_name_len,
                                             bool interface_block,
                                             const SkiaRsSkSLStructFieldDesc* fields,
                                             size_t field_count,
                                             SkiaRsSkSLIRErrorCb err_cb,
                                             void* err_ctx);
bool skia_rs_sksl_ir_type_verify_reference(bool is_builtin_code,
                                           bool has_type,
                                           bool is_generic_or_literal,
                                           bool is_allowed_in_es2,
                                           const uint8_t* name_ptr,
                                           size_t name_len,
                                           SkiaRsSkSLIRErrorCb err_cb,
                                           void* err_ctx);
SkiaRsSkSLIRString skia_rs_sksl_ir_field_description(const SkiaRsSkSLLayout* layout,
                                                     int32_t modifier_flags,
                                                     const uint8_t* type_disp_ptr,
                                                     size_t type_disp_len,
                                                     const uint8_t* name_ptr,
                                                     size_t name_len);
SkiaRsSkSLIRString skia_rs_sksl_ir_struct_def_description(
        const uint8_t* struct_name_ptr,
        size_t struct_name_len,
        const SkiaRsSkSLStructFieldFormatDesc* fields,
        size_t field_count);
SkiaRsSkSLIRString skia_rs_sksl_ir_type_format_coercion_error(const uint8_t* exp_ptr,
                                                              size_t exp_len,
                                                              const uint8_t* found_ptr,
                                                              size_t found_len);
SkiaRsSkSLIRString skia_rs_sksl_ir_type_format_cannot_construct_error(const uint8_t* disp_ptr,
                                                                      size_t disp_len);

int32_t skia_rs_sksl_ir_symbol_instantiate_action(int32_t symbol_kind);
int32_t skia_rs_sksl_ir_symbol_table_decide_add(bool name_is_empty,
                                                bool is_func_decl,
                                                bool existing_in_chain_is_func_decl,
                                                bool at_module_boundary,
                                                bool parent_has_symbol);
bool skia_rs_sksl_ir_symbol_table_should_hoist_array_dim(bool has_parent,
                                                         bool at_module_boundary,
                                                         bool is_builtin_code,
                                                         bool type_is_builtin);
SkiaRsSkSLIRString skia_rs_sksl_ir_symbol_table_duplicate_error(const uint8_t* name_ptr,
                                                                size_t name_len);
SkiaRsSkSLIRString skia_rs_sksl_ir_symbol_table_unknown_ident_error(const uint8_t* name_ptr,
                                                                    size_t name_len);

int32_t skia_rs_sksl_ir_variable_convert_validate(int8_t program_kind,
                                                  const SkiaRsSkSLLayout* layout,
                                                  int32_t* flags,
                                                  bool type_is_unsized_array,
                                                  const uint8_t* name_ptr,
                                                  size_t name_len,
                                                  bool name_is_intrinsic,
                                                  int8_t storage,
                                                  SkiaRsSkSLIRString* out_mangled,
                                                  SkiaRsSkSLIRErrorCb err_cb,
                                                  void* err_ctx);
bool skia_rs_sksl_ir_variable_needs_extended(bool component_is_interface_block,
                                             bool has_mangled_name,
                                             const SkiaRsSkSLLayout* layout);
void skia_rs_sksl_ir_var_decl_error_check(const SkiaRsSkSLVarDeclCheckInput* input,
                                          const bool* ib_field_unsized,
                                          size_t ib_field_count,
                                          SkiaRsSkSLIRErrorCb err_cb,
                                          void* err_ctx);
bool skia_rs_sksl_ir_var_decl_check_pre_coerce_init(bool has_value,
                                                    bool type_is_opaque,
                                                    bool type_is_or_contains_atomic,
                                                    bool type_is_or_contains_array,
                                                    const uint8_t* display_ptr,
                                                    size_t display_len,
                                                    int32_t modifier_flags,
                                                    int8_t storage,
                                                    bool strict_es2,
                                                    SkiaRsSkSLIRErrorCb err_cb,
                                                    void* err_ctx);
bool skia_rs_sksl_ir_var_decl_check_post_coerce(bool has_value,
                                                bool value_is_constant,
                                                bool type_is_opaque,
                                                const uint8_t* display_ptr,
                                                size_t display_len,
                                                int32_t modifier_flags,
                                                int8_t storage,
                                                SkiaRsSkSLIRErrorCb err_cb,
                                                void* err_ctx);
bool skia_rs_sksl_ir_var_decl_check_global_name(int8_t storage,
                                                bool already_defined,
                                                const uint8_t* name_ptr,
                                                size_t name_len,
                                                bool type_is_float4,
                                                SkiaRsSkSLIRErrorCb err_cb,
                                                void* err_ctx);
SkiaRsSkSLIRString skia_rs_sksl_ir_var_decl_description(const SkiaRsSkSLLayout* layout,
                                                        int32_t modifier_flags,
                                                        const uint8_t* base_type_desc_ptr,
                                                        size_t base_type_desc_len,
                                                        const uint8_t* var_name_ptr,
                                                        size_t var_name_len,
                                                        int32_t array_size,
                                                        bool has_value,
                                                        const uint8_t* value_desc_ptr,
                                                        size_t value_desc_len);
bool skia_rs_sksl_ir_interface_block_validate(int8_t program_kind,
                                              bool has_rt_adjust,
                                              bool rt_adjust_is_float4,
                                              SkiaRsSkSLIRErrorCb err_cb,
                                              void* err_ctx);
SkiaRsSkSLIRString skia_rs_sksl_ir_interface_block_description(const SkiaRsSkSLLayout* layout,
                                                               int32_t modifier_flags,
                                                               const uint8_t* type_name_ptr,
                                                               size_t type_name_len,
                                                               const uint8_t* const* field_ptrs,
                                                               const size_t* field_lens,
                                                               size_t field_count,
                                                               const uint8_t* instance_name_ptr,
                                                               size_t instance_name_len,
                                                               int32_t array_size);
int32_t skia_rs_sksl_ir_extension_validate(int8_t program_kind,
                                           const uint8_t* behavior_ptr,
                                           size_t behavior_len,
                                           SkiaRsSkSLIRErrorCb err_cb,
                                           void* err_ctx);
bool skia_rs_sksl_ir_modifiers_decl_validate(int8_t program_kind,
                                             const SkiaRsSkSLLayout* layout,
                                             int32_t flags,
                                             SkiaRsSkSLIRErrorCb err_cb,
                                             void* err_ctx);
int32_t skia_rs_sksl_ir_setting_lookup(int8_t program_kind,
                                       const uint8_t* name_ptr,
                                       size_t name_len,
                                       SkiaRsSkSLIRErrorCb err_cb,
                                       void* err_ctx);
const uint8_t* skia_rs_sksl_ir_setting_name(int32_t setting_kind, size_t* out_len);

SkiaRsSkSLIRString skia_rs_sksl_ir_program_description(const uint8_t* ver_ptr,
                                                       size_t ver_len,
                                                       const uint8_t* const* elem_ptrs,
                                                       const size_t* elem_lens,
                                                       size_t elem_count);
bool skia_rs_sksl_ir_program_is_valid_function(bool symbol_found,
                                               bool is_func_decl,
                                               bool has_definition);
}  // extern "C"

inline std::string take_rust_string(SkiaRsSkSLIRString s) {
    std::string out(reinterpret_cast<const char*>(s.ptr), s.len);
    skia_rs_sksl_ir_free_string(s);
    return out;
}

inline SkiaRsSkSLLayout to_ffi_layout(const SkSL::Layout& l) {
    return SkiaRsSkSLLayout{
        l.fFlags.value(),
        l.fLocation,
        l.fOffset,
        l.fBinding,
        l.fTexture,
        l.fSampler,
        l.fIndex,
        l.fSet,
        l.fBuiltin,
        l.fInputAttachmentIndex,
        l.fLocalSizeX,
        l.fLocalSizeY,
        l.fLocalSizeZ,
    };
}

inline const uint8_t* sv_ptr(std::string_view sv) {
    return reinterpret_cast<const uint8_t*>(sv.data());
}

struct SimpleErrorCtx {
    SkSL::ErrorReporter* errors;
    SkSL::Position pos;
};

void simple_error_cb(void* rawCtx, int32_t, size_t, const uint8_t* msg, size_t len) {
    auto* ctx = static_cast<SimpleErrorCtx*>(rawCtx);
    ctx->errors->error(ctx->pos, std::string_view(reinterpret_cast<const char*>(msg), len));
}

struct DualPosErrorCtx {
    SkSL::ErrorReporter* errors;
    SkSL::Position pos0;
    SkSL::Position pos1;
};

void dual_pos_error_cb(void* rawCtx, int32_t posKind, size_t, const uint8_t* msg, size_t len) {
    auto* ctx = static_cast<DualPosErrorCtx*>(rawCtx);
    SkSL::Position p = (posKind == 0) ? ctx->pos0 : ctx->pos1;
    ctx->errors->error(p, std::string_view(reinterpret_cast<const char*>(msg), len));
}

}  // namespace

namespace SkSL {

// ============================================================================
// SkSLLayout.cpp
// ============================================================================

std::string Layout::paddedDescription() const {
    SkiaRsSkSLLayout fl = to_ffi_layout(*this);
    return take_rust_string(skia_rs_sksl_ir_layout_padded_description(&fl));
}

std::string Layout::description() const {
    SkiaRsSkSLLayout fl = to_ffi_layout(*this);
    return take_rust_string(skia_rs_sksl_ir_layout_description(&fl));
}

bool Layout::checkPermittedLayout(const Context& context,
                                  Position pos,
                                  LayoutFlags permittedLayoutFlags) const {
    SkiaRsSkSLLayout fl = to_ffi_layout(*this);
    SimpleErrorCtx ctx{context.fErrors, pos};
    return skia_rs_sksl_ir_layout_check_permitted(
            &fl, permittedLayoutFlags.value(), simple_error_cb, &ctx);
}

bool Layout::operator==(const Layout& other) const {
    SkiaRsSkSLLayout a = to_ffi_layout(*this);
    SkiaRsSkSLLayout b = to_ffi_layout(other);
    return skia_rs_sksl_ir_layout_equals(&a, &b);
}

// ============================================================================
// SkSLModifierFlags.cpp
// ============================================================================

std::string ModifierFlags::paddedDescription() const {
    return take_rust_string(skia_rs_sksl_ir_modifier_flags_padded_description(this->value()));
}

std::string ModifierFlags::description() const {
    return take_rust_string(skia_rs_sksl_ir_modifier_flags_description(this->value()));
}

bool ModifierFlags::checkPermittedFlags(const Context& context,
                                        Position pos,
                                        ModifierFlags permittedModifierFlags) const {
    SimpleErrorCtx ctx{context.fErrors, pos};
    return skia_rs_sksl_ir_modifier_flags_check_permitted(
            this->value(), permittedModifierFlags.value(), simple_error_cb, &ctx);
}

// ============================================================================
// SkSLModifiersDeclaration.cpp
// ============================================================================

std::unique_ptr<ModifiersDeclaration> ModifiersDeclaration::Convert(const Context& context,
                                                                    const Modifiers& modifiers) {
    SkiaRsSkSLLayout fl = to_ffi_layout(modifiers.fLayout);
    SimpleErrorCtx ctx{context.fErrors, modifiers.fPosition};
    if (!skia_rs_sksl_ir_modifiers_decl_validate(static_cast<int8_t>(context.fConfig->fKind),
                                                 &fl,
                                                 modifiers.fFlags.value(),
                                                 simple_error_cb,
                                                 &ctx)) {
        return nullptr;
    }
    return ModifiersDeclaration::Make(context, modifiers);
}

std::unique_ptr<ModifiersDeclaration> ModifiersDeclaration::Make(const Context& context,
                                                                 const Modifiers& modifiers) {
    [[maybe_unused]] SkSL::ProgramKind kind = context.fConfig->fKind;
    SkASSERT(ProgramConfig::IsFragment(kind) || ProgramConfig::IsVertex(kind) ||
             ProgramConfig::IsCompute(kind));

    return std::make_unique<ModifiersDeclaration>(
            modifiers.fPosition, modifiers.fLayout, modifiers.fFlags);
}

// ============================================================================
// SkSLExtension.cpp
// ============================================================================

std::unique_ptr<Extension> Extension::Convert(const Context& context,
                                              Position pos,
                                              std::string_view name,
                                              std::string_view behaviorText) {
    SimpleErrorCtx ctx{context.fErrors, pos};
    int32_t action = skia_rs_sksl_ir_extension_validate(
            static_cast<int8_t>(context.fConfig->fKind),
            sv_ptr(behaviorText),
            behaviorText.size(),
            simple_error_cb,
            &ctx);
    if (action == 2) {
        return Extension::Make(context, pos, name);
    }
    return nullptr;
}

std::unique_ptr<Extension> Extension::Make(const Context& context,
                                           Position pos,
                                           std::string_view name) {
    SkASSERT(!ProgramConfig::IsRuntimeEffect(context.fConfig->fKind));
    return std::make_unique<SkSL::Extension>(pos, name);
}

// ============================================================================
// SkSLSetting.cpp
// ============================================================================

namespace {
constexpr Setting::CapsPtr kSettingCapsPtrs[8] = {
    &ShaderCaps::fMustDoOpBetweenFloorAndAbs,
    &ShaderCaps::fMustGuardDivisionEvenAfterExplicitZeroCheck,
    &ShaderCaps::fAtan2ImplementedAsAtanYOverX,
    &ShaderCaps::fFloatIs32Bits,
    &ShaderCaps::fIntegerSupport,
    &ShaderCaps::fBuiltinDeterminantSupport,
    &ShaderCaps::fRewriteMatrixVectorMultiply,
    &ShaderCaps::fPerlinNoiseRoundingFix,
};
}  // namespace

std::string_view Setting::name() const {
    for (int32_t i = 0; i < 8; ++i) {
        if (kSettingCapsPtrs[i] == fCapsPtr) {
            size_t len = 0;
            const uint8_t* ptr = skia_rs_sksl_ir_setting_name(i, &len);
            return std::string_view(reinterpret_cast<const char*>(ptr), len);
        }
    }
    SkUNREACHABLE;
}

std::unique_ptr<Expression> Setting::Convert(const Context& context,
                                             Position pos,
                                             const std::string_view& name) {
    SkASSERT(context.fConfig);
    SimpleErrorCtx ctx{context.fErrors, pos};
    int32_t kind = skia_rs_sksl_ir_setting_lookup(static_cast<int8_t>(context.fConfig->fKind),
                                                  sv_ptr(name),
                                                  name.size(),
                                                  simple_error_cb,
                                                  &ctx);
    if (kind < 0 || kind >= 8) {
        return nullptr;
    }
    return Setting::Make(context, pos, kSettingCapsPtrs[kind]);
}

std::unique_ptr<Expression> Setting::Make(const Context& context, Position pos, CapsPtr capsPtr) {
    SkASSERT(ProgramConfig::AllowsPrivateIdentifiers(context.fConfig->fKind));
    return std::make_unique<Setting>(pos, capsPtr, context.fTypes.fBool.get());
}

std::unique_ptr<Expression> Setting::toLiteral(const ShaderCaps& caps) const {
    return Literal::MakeBool(fPosition, caps.*fCapsPtr, &this->type());
}

// ============================================================================
// SkSLSymbol.cpp
// ============================================================================

std::unique_ptr<Expression> Symbol::instantiate(const Context& context, Position pos) const {
    switch (skia_rs_sksl_ir_symbol_instantiate_action(static_cast<int32_t>(this->kind()))) {
        case 1:  // FunctionReference
            return std::make_unique<FunctionReference>(
                    context, pos, &this->as<FunctionDeclaration>());
        case 2: {  // VariableReference
            const Variable* var = &this->as<Variable>();
            return VariableReference::Make(pos, var, VariableReference::RefKind::kRead);
        }
        case 3: {  // FieldAccess
            const FieldSymbol* field = &this->as<FieldSymbol>();
            auto base = VariableReference::Make(
                    pos, &field->owner(), VariableReference::RefKind::kRead);
            return FieldAccess::Make(context,
                                     pos,
                                     std::move(base),
                                     field->fieldIndex(),
                                     FieldAccess::OwnerKind::kAnonymousInterfaceBlock);
        }
        case 4:  // TypeReference
            return TypeReference::Convert(context, pos, &this->as<Type>());
        default:
            SkDEBUGFAILF("unsupported symbol type %d\n", fKind);
            return nullptr;
    }
}

// ============================================================================
// SkSLSymbolTable.cpp
// ============================================================================

std::unique_ptr<SymbolTable> SymbolTable::insertNewParent() {
    auto newTable = std::make_unique<SymbolTable>(fParent, fBuiltin);
    fParent = newTable.get();
    return newTable;
}

bool SymbolTable::isType(std::string_view name) const {
    const Symbol* symbol = this->find(name);
    return symbol && symbol->is<Type>();
}

bool SymbolTable::isBuiltinType(std::string_view name) const {
    if (!this->isBuiltin()) {
        return fParent && fParent->isBuiltinType(name);
    }
    return this->isType(name);
}

const Symbol* SymbolTable::findBuiltinSymbol(std::string_view name) const {
    if (!this->isBuiltin()) {
        return fParent ? fParent->findBuiltinSymbol(name) : nullptr;
    }
    return this->find(name);
}

bool SymbolTable::wouldShadowSymbolsFrom(const SymbolTable* other) const {
    const SymbolTable* self = this;
    if (self->count() > other->count()) {
        std::swap(self, other);
    }

    bool foundShadow = false;
    self->fSymbols.foreach([&](const SymbolKey& key, const Symbol*) {
        if (foundShadow) {
            return;
        }
        if (other->fSymbols.find(key) != nullptr) {
            foundShadow = true;
        }
    });
    return foundShadow;
}

Symbol* SymbolTable::lookup(const SymbolKey& key) const {
    Symbol** symbolPPtr = fSymbols.find(key);
    if (symbolPPtr) {
        return *symbolPPtr;
    }
    return fParent ? fParent->lookup(key) : nullptr;
}

void SymbolTable::renameSymbol(const Context& context, Symbol* symbol, std::string_view newName) {
    if (symbol->is<FunctionDeclaration>()) {
        for (FunctionDeclaration* fn = &symbol->as<FunctionDeclaration>(); fn != nullptr;
             fn = fn->mutableNextOverload()) {
            fn->setName(newName);
        }
    } else {
        symbol->setName(newName);
    }
    this->addWithoutOwnership(context, symbol);
}

std::unique_ptr<Symbol> SymbolTable::removeSymbol(const Symbol* symbol) {
    if (fSymbols.removeIfExists(MakeSymbolKey(symbol->name()))) {
        for (std::unique_ptr<Symbol>& owned : fOwnedSymbols) {
            if (symbol == owned.get()) {
                return std::move(owned);
            }
        }
    }
    return nullptr;
}

void SymbolTable::moveSymbolTo(SymbolTable* otherTable, Symbol* sym, const Context& context) {
    if (std::unique_ptr<Symbol> ownedSymbol = this->removeSymbol(sym)) {
        otherTable->add(context, std::move(ownedSymbol));
    } else {
        otherTable->addWithoutOwnership(context, sym);
    }
}

const std::string* SymbolTable::takeOwnershipOfString(std::string str) {
    fOwnedStrings.push_front(std::move(str));
    return &fOwnedStrings.front();
}

void SymbolTable::addWithoutOwnership(const Context& context, Symbol* symbol) {
    if (!this->addWithoutOwnership(symbol)) {
        std::string_view name = symbol->name();
        context.fErrors->error(
                symbol->position(),
                take_rust_string(
                        skia_rs_sksl_ir_symbol_table_duplicate_error(sv_ptr(name), name.size())));
    }
}

void SymbolTable::addWithoutOwnershipOrDie(Symbol* symbol) {
    if (!this->addWithoutOwnership(symbol)) {
        SK_ABORT("symbol '%.*s' was already defined",
                 (int)symbol->name().size(), symbol->name().data());
    }
}

bool SymbolTable::addWithoutOwnership(Symbol* symbol) {
    std::string_view name = symbol->name();
    if (name.empty()) {
        return true;
    }
    auto key = MakeSymbolKey(name);
    bool isFuncDecl = symbol->is<FunctionDeclaration>();
    Symbol* existingSymbol = isFuncDecl ? this->lookup(key) : nullptr;
    bool existingIsFunc = existingSymbol && existingSymbol->is<FunctionDeclaration>();
    bool parentHas = (fAtModuleBoundary && fParent) ? (fParent->lookup(key) != nullptr) : false;

    switch (skia_rs_sksl_ir_symbol_table_decide_add(
            false, isFuncDecl, existingIsFunc, fAtModuleBoundary, parentHas)) {
        case 0:  // IgnoreNameless
            return true;
        case 1: {  // ChainFunctionOverload
            FunctionDeclaration* existingDecl = &existingSymbol->as<FunctionDeclaration>();
            symbol->as<FunctionDeclaration>().setNextOverload(existingDecl);
            fSymbols[key] = symbol;
            return true;
        }
        case 2:  // RejectModuleBoundaryDuplicate
            return false;
        case 3:  // InsertLocal
        default:
            std::swap(symbol, fSymbols[key]);
            return symbol == nullptr;
    }
}

void SymbolTable::injectWithoutOwnership(Symbol* symbol) {
    auto key = MakeSymbolKey(symbol->name());
    fSymbols[key] = symbol;
}

const Type* SymbolTable::addArrayDimension(const Context& context,
                                           const Type* type,
                                           int arraySize) {
    if (arraySize == 0) {
        return type;
    }
    if (skia_rs_sksl_ir_symbol_table_should_hoist_array_dim(fParent != nullptr,
                                                            fAtModuleBoundary,
                                                            context.fConfig->isBuiltinCode(),
                                                            type->isBuiltin())) {
        return fParent->addArrayDimension(context, type, arraySize);
    }
    std::string arrayName = type->getArrayName(arraySize);
    if (const Symbol* existingSymbol = this->find(arrayName)) {
        const Type* existingType = &existingSymbol->as<Type>();
        if (existingType->isArray() && type->matches(existingType->componentType())) {
            return existingType;
        }
    }
    const std::string* arrayNamePtr = this->takeOwnershipOfString(std::move(arrayName));
    return this->add(context, Type::MakeArrayType(context, *arrayNamePtr, *type, arraySize));
}

std::unique_ptr<Expression> SymbolTable::instantiateSymbolRef(const Context& context,
                                                              std::string_view name,
                                                              Position pos) {
    if (const Symbol* symbol = this->find(name)) {
        return symbol->instantiate(context, pos);
    }
    context.fErrors->error(
            pos,
            take_rust_string(
                    skia_rs_sksl_ir_symbol_table_unknown_ident_error(sv_ptr(name), name.size())));
    return nullptr;
}

// ============================================================================
// SkSLType.cpp
// ============================================================================

class AliasType final : public Type {
public:
    AliasType(std::string_view name, const Type& targetType)
            : INHERITED(name, targetType.abbreviatedName(), targetType.typeKind())
            , fTargetType(targetType) {}

    const Type& resolve() const override { return *fTargetType; }
    const Type& componentType() const override { return fTargetType->componentType(); }
    NumberKind numberKind() const override { return fTargetType->numberKind(); }
    int priority() const override { return fTargetType->priority(); }
    int columns() const override { return fTargetType->columns(); }
    int rows() const override { return fTargetType->rows(); }
    int bitWidth() const override { return fTargetType->bitWidth(); }
    bool isAllowedInES2() const override { return fTargetType->isAllowedInES2(); }
    bool isOrContainsBool() const override { return fTargetType->isOrContainsBool(); }
    bool isOrContainsAtomic() const override { return fTargetType->isOrContainsAtomic(); }
    size_t slotCount() const override { return fTargetType->slotCount(); }
    const Type& slotType(size_t n) const override { return fTargetType->slotType(n); }
    SpvDim_ dimensions() const override { return fTargetType->dimensions(); }
    bool isDepth() const override { return fTargetType->isDepth(); }
    bool isArrayedTexture() const override { return fTargetType->isArrayedTexture(); }
    bool isScalar() const override { return fTargetType->isScalar(); }
    bool isLiteral() const override { return fTargetType->isLiteral(); }
    bool isVector() const override { return fTargetType->isVector(); }
    bool isMatrix() const override { return fTargetType->isMatrix(); }
    bool isArray() const override { return fTargetType->isArray(); }
    bool isUnsizedArray() const override { return fTargetType->isUnsizedArray(); }
    bool isStruct() const override { return fTargetType->isStruct(); }
    bool isInterfaceBlock() const override { return fTargetType->isInterfaceBlock(); }
    bool isMultisampled() const override { return fTargetType->isMultisampled(); }
    TextureAccess textureAccess() const override { return fTargetType->textureAccess(); }
    SkSpan<const Type* const> coercibleTypes() const override {
        return fTargetType->coercibleTypes();
    }

private:
    using INHERITED = Type;
    const raw_ref<const Type> fTargetType;
};

class ArrayType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kArray;

    ArrayType(std::string_view name, const char* abbrev, const Type& componentType, int count,
              bool isBuiltin)
            : INHERITED(name, abbrev, kTypeKind)
            , fComponentType(componentType)
            , fCount(count)
            , fIsBuiltin(isBuiltin) {
        SkASSERT(count > 0 || count == kUnsizedArray);
        SkASSERT(!componentType.is<ArrayType>());
    }

    bool matches(const Type& otherType) const override {
        const Type& that = otherType.resolve();
        return that.isArray() && this->columns() == that.columns() &&
               this->componentType().matches(that.componentType());
    }
    bool isArray() const override { return true; }
    bool isBuiltin() const override { return fIsBuiltin; }
    bool isOrContainsArray() const override { return true; }
    bool isOrContainsAtomic() const override { return fComponentType->isOrContainsAtomic(); }
    bool isOrContainsBool() const override { return fComponentType->isOrContainsBool(); }
    bool isUnsizedArray() const override { return fCount == kUnsizedArray; }
    bool isOrContainsUnsizedArray() const override {
        return this->isUnsizedArray() || fComponentType->isOrContainsUnsizedArray();
    }
    const Type& componentType() const override { return *fComponentType; }
    int columns() const override { return fCount; }
    int bitWidth() const override { return fComponentType->bitWidth(); }
    bool isAllowedInES2() const override { return fComponentType->isAllowedInES2(); }
    bool isAllowedInUniform(Position* errorPosition) const override {
        return fComponentType->isAllowedInUniform(errorPosition);
    }
    size_t slotCount() const override {
        SkASSERT(fCount != kUnsizedArray);
        SkASSERT(fCount > 0);
        return fCount * fComponentType->slotCount();
    }
    const Type& slotType(size_t n) const override {
        SkASSERT(fCount == kUnsizedArray || n < this->slotCount());
        return fComponentType->slotType(n % fComponentType->slotCount());
    }

private:
    using INHERITED = Type;
    const raw_ref<const Type, DanglingUntriaged> fComponentType;
    int fCount;
    bool fIsBuiltin;
};

class GenericType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kGeneric;

    GenericType(const char* name, SkSpan<const Type* const> coercibleTypes, const Type* slotType)
            : INHERITED(name, "G", kTypeKind)
            , fSlotType(slotType) {
        fNumTypes = coercibleTypes.size();
        SkASSERT(fNumTypes <= std::size(fCoercibleTypes));
        std::copy(coercibleTypes.begin(), coercibleTypes.end(), fCoercibleTypes);
    }

    SkSpan<const Type* const> coercibleTypes() const override {
        return SkSpan(fCoercibleTypes, fNumTypes);
    }
    const Type& slotType(size_t) const override { return *fSlotType; }

private:
    using INHERITED = Type;
    const Type* fCoercibleTypes[9];
    raw_ptr<const Type> fSlotType;
    size_t fNumTypes;
};

class LiteralType : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kLiteral;

    LiteralType(const char* name, const Type& scalarType, int8_t priority)
            : INHERITED(name, "L", kTypeKind)
            , fScalarType(scalarType)
            , fPriority(priority) {}

    const Type& scalarTypeForLiteral() const override { return *fScalarType; }
    int priority() const override { return fPriority; }
    int columns() const override { return 1; }
    int rows() const override { return 1; }
    NumberKind numberKind() const override { return fScalarType->numberKind(); }
    int bitWidth() const override { return fScalarType->bitWidth(); }
    double minimumValue() const override { return fScalarType->minimumValue(); }
    double maximumValue() const override { return fScalarType->maximumValue(); }
    bool isScalar() const override { return true; }
    bool isLiteral() const override { return true; }
    bool isOrContainsBool() const override { return fScalarType->isBoolean(); }
    size_t slotCount() const override { return 1; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n == 0);
        return *fScalarType;
    }

private:
    using INHERITED = Type;
    const raw_ref<const Type> fScalarType;
    int8_t fPriority;
};

class ScalarType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kScalar;

    ScalarType(std::string_view name, const char* abbrev, NumberKind numberKind, int8_t priority,
               int8_t bitWidth)
            : INHERITED(name, abbrev, kTypeKind)
            , fNumberKind(numberKind)
            , fPriority(priority)
            , fBitWidth(bitWidth) {}

    NumberKind numberKind() const override { return fNumberKind; }
    int priority() const override { return fPriority; }
    int bitWidth() const override { return fBitWidth; }
    int columns() const override { return 1; }
    int rows() const override { return 1; }
    bool isScalar() const override { return true; }
    bool isAllowedInES2() const override { return fNumberKind != NumberKind::kUnsigned; }
    bool isAllowedInUniform(Position*) const override {
        return fNumberKind != NumberKind::kBoolean;
    }
    bool isOrContainsBool() const override { return fNumberKind == NumberKind::kBoolean; }
    size_t slotCount() const override { return 1; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n == 0);
        return *this;
    }
    double minimumValue() const override {
        return skia_rs_sksl_ir_type_scalar_min_value(static_cast<int8_t>(fNumberKind), fBitWidth);
    }
    double maximumValue() const override {
        return skia_rs_sksl_ir_type_scalar_max_value(static_cast<int8_t>(fNumberKind), fBitWidth);
    }

private:
    using INHERITED = Type;
    NumberKind fNumberKind;
    int8_t fPriority;
    int8_t fBitWidth;
};

class AtomicType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kAtomic;

    AtomicType(std::string_view name, const char* abbrev) : INHERITED(name, abbrev, kTypeKind) {}

    bool isAllowedInES2() const override { return false; }
    bool isAllowedInUniform(Position*) const override { return false; }
    bool isOrContainsAtomic() const override { return true; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n == 0);
        return *this;
    }

private:
    using INHERITED = Type;
};

class MatrixType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kMatrix;

    MatrixType(std::string_view name, const char* abbrev, const Type& componentType,
               int8_t columns, int8_t rows)
            : INHERITED(name, abbrev, kTypeKind)
            , fComponentType(componentType.as<ScalarType>())
            , fColumns(columns)
            , fRows(rows) {
        SkASSERT(columns >= 2 && columns <= 4);
        SkASSERT(rows >= 2 && rows <= 4);
    }

    const ScalarType& componentType() const override { return *fComponentType; }
    int columns() const override { return fColumns; }
    int rows() const override { return fRows; }
    int bitWidth() const override { return this->componentType().bitWidth(); }
    bool isMatrix() const override { return true; }
    bool isAllowedInES2() const override { return fColumns == fRows; }
    size_t slotCount() const override { return fColumns * fRows; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n < this->slotCount());
        return *fComponentType;
    }

private:
    using INHERITED = Type;
    const raw_ref<const ScalarType> fComponentType;
    int8_t fColumns;
    int8_t fRows;
};

class TextureType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kTexture;

    TextureType(const char* name, SpvDim_ dimensions, bool isDepth, bool isArrayed,
                bool isMultisampled, TextureAccess textureAccess)
            : INHERITED(name, "T", kTypeKind)
            , fDimensions(dimensions)
            , fIsDepth(isDepth)
            , fIsArrayed(isArrayed)
            , fIsMultisampled(isMultisampled)
            , fTextureAccess(textureAccess) {}

    SpvDim_ dimensions() const override { return fDimensions; }
    bool isDepth() const override { return fIsDepth; }
    bool isArrayedTexture() const override { return fIsArrayed; }
    bool isMultisampled() const override { return fIsMultisampled; }
    TextureAccess textureAccess() const override { return fTextureAccess; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n == 0);
        return *this;
    }

private:
    using INHERITED = Type;
    SpvDim_ fDimensions;
    bool fIsDepth;
    bool fIsArrayed;
    bool fIsMultisampled;
    TextureAccess fTextureAccess;
};

class SamplerType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kSampler;

    SamplerType(const char* name, const Type& textureType)
            : INHERITED(name, "Z", kTypeKind)
            , fTextureType(textureType.as<TextureType>()) {
        SkASSERT(this->textureAccess() == TextureAccess::kSample);
        SkASSERT(this->dimensions() != SpvDimSubpassData);
    }

    const TextureType& textureType() const override { return *fTextureType; }
    SpvDim_ dimensions() const override { return fTextureType->dimensions(); }
    bool isDepth() const override { return fTextureType->isDepth(); }
    bool isArrayedTexture() const override { return fTextureType->isArrayedTexture(); }
    bool isMultisampled() const override { return fTextureType->isMultisampled(); }
    TextureAccess textureAccess() const override { return fTextureType->textureAccess(); }
    const Type& slotType(size_t n) const override {
        SkASSERT(n == 0);
        return *this;
    }

private:
    using INHERITED = Type;
    const raw_ref<const TextureType> fTextureType;
};

class StructType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kStruct;

    StructType(Position pos, std::string_view name, TArray<Field> fields, int nestingDepth,
               bool interfaceBlock, bool isBuiltin)
            : INHERITED(std::move(name), "S", kTypeKind, pos)
            , fFields(std::move(fields))
            , fNestingDepth(nestingDepth)
            , fInterfaceBlock(interfaceBlock)
            , fIsBuiltin(isBuiltin) {
        for (const Field& f : fFields) {
            fContainsArray        = fContainsArray        || f.fType->isOrContainsArray();
            fContainsUnsizedArray = fContainsUnsizedArray || f.fType->isOrContainsUnsizedArray();
            fContainsAtomic       = fContainsAtomic       || f.fType->isOrContainsAtomic();
            fContainsBool         = fContainsBool         || f.fType->isOrContainsBool();
            fIsAllowedInES2       = fIsAllowedInES2       && f.fType->isAllowedInES2();
        }
        for (const Field& f : fFields) {
            Position errorPosition = f.fPosition;
            if (!f.fType->isAllowedInUniform(&errorPosition)) {
                fUniformErrorPosition = errorPosition;
                break;
            }
        }
        if (!fContainsUnsizedArray) {
            for (const Field& f : fFields) {
                fSlotCount += f.fType->slotCount();
            }
        }
    }

    SkSpan<const Field> fields() const override { return fFields; }
    bool isStruct() const override { return true; }
    bool isInterfaceBlock() const override { return fInterfaceBlock; }
    bool isBuiltin() const override { return fIsBuiltin; }
    bool isAllowedInES2() const override { return fIsAllowedInES2; }
    bool isAllowedInUniform(Position* errorPosition) const override {
        if (errorPosition != nullptr) {
            *errorPosition = fUniformErrorPosition;
        }
        return !fUniformErrorPosition.valid();
    }
    bool isOrContainsArray() const override { return fContainsArray; }
    bool isOrContainsUnsizedArray() const override { return fContainsUnsizedArray; }
    bool isOrContainsAtomic() const override { return fContainsAtomic; }
    bool isOrContainsBool() const override { return fContainsBool; }
    size_t slotCount() const override {
        SkASSERT(!fContainsUnsizedArray);
        return fSlotCount;
    }
    int structNestingDepth() const override { return fNestingDepth; }
    const Type& slotType(size_t n) const override {
        for (const Field& field : fFields) {
            size_t fieldSlots = field.fType->slotCount();
            if (n < fieldSlots) {
                return field.fType->slotType(n);
            } else {
                n -= fieldSlots;
            }
        }
        SkDEBUGFAIL("slot index out of range");
        return *this;
    }

private:
    using INHERITED = Type;
    TArray<Field> fFields;
    size_t fSlotCount = 0;
    int fNestingDepth = 0;
    Position fUniformErrorPosition = {};
    bool fInterfaceBlock = false;
    bool fContainsArray = false;
    bool fContainsUnsizedArray = false;
    bool fContainsAtomic = false;
    bool fContainsBool = false;
    bool fIsBuiltin = false;
    bool fIsAllowedInES2 = true;
};

class VectorType final : public Type {
public:
    inline static constexpr TypeKind kTypeKind = TypeKind::kVector;

    VectorType(std::string_view name, const char* abbrev, const Type& componentType,
               int8_t columns)
            : INHERITED(name, abbrev, kTypeKind)
            , fComponentType(componentType.as<ScalarType>())
            , fColumns(columns) {
        SkASSERT(columns >= 2 && columns <= 4);
    }

    const ScalarType& componentType() const override { return *fComponentType; }
    int columns() const override { return fColumns; }
    int rows() const override { return 1; }
    int bitWidth() const override { return this->componentType().bitWidth(); }
    bool isVector() const override { return true; }
    bool isAllowedInES2() const override { return fComponentType->isAllowedInES2(); }
    bool isAllowedInUniform(Position* errorPosition) const override {
        return fComponentType->isAllowedInUniform(errorPosition);
    }
    bool isOrContainsBool() const override { return fComponentType->isOrContainsBool(); }
    size_t slotCount() const override { return fColumns; }
    const Type& slotType(size_t n) const override {
        SkASSERT(n < SkToSizeT(fColumns));
        return *fComponentType;
    }

private:
    using INHERITED = Type;
    const raw_ref<const ScalarType> fComponentType;
    int8_t fColumns;
};

std::string Type::getArrayName(int arraySize) const {
    std::string_view name = this->name();
    return take_rust_string(
            skia_rs_sksl_ir_type_get_array_name(sv_ptr(name), name.size(), arraySize));
}

std::unique_ptr<Type> Type::MakeAliasType(std::string_view name, const Type& targetType) {
    return std::make_unique<AliasType>(std::move(name), targetType);
}

std::unique_ptr<Type> Type::MakeArrayType(const Context& context,
                                          std::string_view name,
                                          const Type& componentType,
                                          int columns) {
    return std::make_unique<ArrayType>(std::move(name), componentType.abbreviatedName(),
                                       componentType, columns, context.fConfig->isBuiltinCode());
}

std::unique_ptr<Type> Type::MakeGenericType(const char* name,
                                            SkSpan<const Type* const> types,
                                            const Type* slotType) {
    return std::make_unique<GenericType>(name, types, slotType);
}

std::unique_ptr<Type> Type::MakeLiteralType(const char* name, const Type& scalarType,
                                            int8_t priority) {
    return std::make_unique<LiteralType>(name, scalarType, priority);
}

std::unique_ptr<Type> Type::MakeMatrixType(std::string_view name, const char* abbrev,
                                           const Type& componentType, int columns, int8_t rows) {
    return std::make_unique<MatrixType>(name, abbrev, componentType, columns, rows);
}

std::unique_ptr<Type> Type::MakeSamplerType(const char* name, const Type& textureType) {
    return std::make_unique<SamplerType>(name, textureType);
}

std::unique_ptr<Type> Type::MakeSpecialType(const char* name, const char* abbrev,
                                            Type::TypeKind typeKind) {
    return std::unique_ptr<Type>(new Type(name, abbrev, typeKind));
}

std::unique_ptr<Type> Type::MakeScalarType(std::string_view name, const char* abbrev,
                                           Type::NumberKind numberKind, int8_t priority,
                                           int8_t bitWidth) {
    return std::make_unique<ScalarType>(name, abbrev, numberKind, priority, bitWidth);
}

std::unique_ptr<Type> Type::MakeAtomicType(std::string_view name, const char* abbrev) {
    return std::make_unique<AtomicType>(name, abbrev);
}

std::unique_ptr<Type> Type::MakeStructType(const Context& context,
                                           Position pos,
                                           std::string_view name,
                                           TArray<Field> fields,
                                           bool interfaceBlock) {
    std::vector<std::string> displayNames;
    displayNames.reserve(fields.size());
    std::vector<SkiaRsSkSLStructFieldDesc> descs;
    descs.reserve(fields.size());

    for (const Field& f : fields) {
        displayNames.push_back(f.fType->displayName());
        const std::string& disp = displayNames.back();
        bool unsized = f.fType->isOrContainsUnsizedArray();
        descs.push_back(SkiaRsSkSLStructFieldDesc{
            sv_ptr(f.fName),
            f.fName.size(),
            f.fModifierFlags.value(),
            f.fLayout.fFlags.value(),
            f.fType->isVoid(),
            f.fType->isOpaque(),
            f.fType->isAtomic(),
            f.fType->isOrContainsBool(),
            unsized,
            unsized ? 0 : f.fType->slotCount(),
            f.fType->structNestingDepth(),
            sv_ptr(disp),
            disp.size(),
        });
    }

    struct StructErrCtx {
        ErrorReporter* errors;
        Position structPos;
        const TArray<Field>* fields;
    } errCtx{context.fErrors, pos, &fields};

    auto errCb = [](void* rawCtx, int32_t posKind, size_t fieldIdx, const uint8_t* msg,
                    size_t len) {
        auto* c = static_cast<StructErrCtx*>(rawCtx);
        Position p = (posKind == 0) ? c->structPos : (*c->fields)[fieldIdx].fPosition;
        c->errors->error(p, std::string_view(reinterpret_cast<const char*>(msg), len));
    };

    int32_t nestingDepthPlusOne = skia_rs_sksl_ir_type_validate_struct(
            sv_ptr(name),
            name.size(),
            interfaceBlock,
            descs.data(),
            descs.size(),
            errCb,
            &errCtx);

    return std::make_unique<StructType>(pos, name, std::move(fields), nestingDepthPlusOne,
                                        interfaceBlock, context.fConfig->isBuiltinCode());
}

std::unique_ptr<Type> Type::MakeTextureType(const char* name, SpvDim_ dimensions, bool isDepth,
                                            bool isArrayedTexture, bool isMultisampled,
                                            TextureAccess textureAccess) {
    return std::make_unique<TextureType>(name, dimensions, isDepth, isArrayedTexture,
                                         isMultisampled, textureAccess);
}

std::unique_ptr<Type> Type::MakeVectorType(std::string_view name, const char* abbrev,
                                           const Type& componentType, int columns) {
    return std::make_unique<VectorType>(name, abbrev, componentType, columns);
}

CoercionCost Type::coercionCost(const Type& other) const {
    if (this->matches(other)) {
        return CoercionCost::Free();
    }
    if (this->typeKind() == other.typeKind() &&
        (this->isVector() || this->isMatrix() || this->isArray())) {
        SkiaRsSkSLCoercionTypeDesc src{
            static_cast<int8_t>(this->typeKind()),
            this->isVector(),
            this->isMatrix(),
            this->isArray(),
            this->isLiteral(),
            static_cast<int8_t>(this->numberKind()),
            0,
            this->columns(),
            this->isMatrix() ? this->rows() : 1,
        };
        SkiaRsSkSLCoercionTypeDesc dst{
            static_cast<int8_t>(other.typeKind()),
            other.isVector(),
            other.isMatrix(),
            other.isArray(),
            other.isLiteral(),
            static_cast<int8_t>(other.numberKind()),
            0,
            other.columns(),
            other.isMatrix() ? other.rows() : 1,
        };
        if (!skia_rs_sksl_ir_type_can_coerce_compound(&src, &dst)) {
            return CoercionCost::Impossible();
        }
        return this->componentType().coercionCost(other.componentType());
    }
    if (this->isNumber() && other.isNumber()) {
        SkiaRsSkSLCoercionCost c = skia_rs_sksl_ir_type_scalar_coercion_cost(
                this->isLiteral(),
                static_cast<int8_t>(this->numberKind()),
                this->priority(),
                static_cast<int8_t>(other.numberKind()),
                other.priority());
        return CoercionCost{c.normal_cost, c.narrowing_cost, c.impossible};
    }
    if (fTypeKind == TypeKind::kGeneric) {
        SkSpan<const Type* const> types = this->coercibleTypes();
        for (size_t i = 0; i < types.size(); ++i) {
            if (types[i]->matches(other)) {
                SkiaRsSkSLCoercionCost c = skia_rs_sksl_ir_type_generic_coercion_cost(true, i);
                return CoercionCost{c.normal_cost, c.narrowing_cost, c.impossible};
            }
        }
    }
    SkiaRsSkSLCoercionCost imp = skia_rs_sksl_ir_type_generic_coercion_cost(false, 0);
    return CoercionCost{imp.normal_cost, imp.narrowing_cost, imp.impossible};
}

const Type* Type::applyQualifiers(const Context& context,
                                  ModifierFlags* modifierFlags,
                                  Position pos) const {
    const Type* type = this->applyPrecisionQualifiers(context, modifierFlags, pos);
    type = type->applyAccessQualifiers(context, modifierFlags, pos);
    return type;
}

const Type* Type::applyPrecisionQualifiers(const Context& context,
                                           ModifierFlags* modifierFlags,
                                           Position pos) const {
    int32_t rawFlags = modifierFlags->value();
    const Type& component = this->componentType();
    std::string disp = this->displayName();
    SimpleErrorCtx ctx{context.fErrors, pos};

    int32_t outcome = skia_rs_sksl_ir_type_apply_precision_qualifiers(
            static_cast<int8_t>(context.fConfig->fKind),
            &rawFlags,
            component.highPrecision(),
            static_cast<int8_t>(component.numberKind()),
            sv_ptr(disp),
            disp.size(),
            simple_error_cb,
            &ctx);
    *modifierFlags = ModifierFlags(static_cast<ModifierFlag>(rawFlags));

    const Type* mediumpType = nullptr;
    switch (outcome) {
        case 0:  // KeepSelf
            return this;
        case 1:  // ToHalf
            mediumpType = context.fTypes.fHalf.get();
            break;
        case 2:  // ToShort
            mediumpType = context.fTypes.fShort.get();
            break;
        case 3:  // ToUShort
            mediumpType = context.fTypes.fUShort.get();
            break;
        case 4:  // ToPoisonCompound
            mediumpType = context.fTypes.fPoison.get();
            break;
        case 5:  // ErrorPoison
        default:
            return context.fTypes.fPoison.get();
    }

    return this->isArray()
                   ? context.fSymbolTable->addArrayDimension(context, mediumpType, this->columns())
                   : &mediumpType->toCompound(context, this->columns(), this->rows());
}

const Type* Type::applyAccessQualifiers(const Context& context,
                                        ModifierFlags* modifierFlags,
                                        Position pos) const {
    int32_t rawFlags = modifierFlags->value();
    std::string disp = this->displayName();
    SimpleErrorCtx ctx{context.fErrors, pos};

    int32_t outcome = skia_rs_sksl_ir_type_apply_access_qualifiers(
            this->matches(*context.fTypes.fTexture2D),
            &rawFlags,
            sv_ptr(disp),
            disp.size(),
            simple_error_cb,
            &ctx);
    *modifierFlags = ModifierFlags(static_cast<ModifierFlag>(rawFlags));

    switch (outcome) {
        case 1:  return context.fTypes.fReadOnlyTexture2D.get();
        case 2:  return context.fTypes.fWriteOnlyTexture2D.get();
        default: return this;
    }
}

const Type& Type::toCompound(const Context& context, int columns, int rows) const {
    SkASSERT(this->isScalar());
    if (columns == 1 && rows == 1) {
        return *this;
    }
    if (this->matches(*context.fTypes.fFloat) || this->matches(*context.fTypes.fFloatLiteral)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fFloat;
                    case 2: return *context.fTypes.fFloat2;
                    case 3: return *context.fTypes.fFloat3;
                    case 4: return *context.fTypes.fFloat4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            case 2:
                switch (columns) {
                    case 2: return *context.fTypes.fFloat2x2;
                    case 3: return *context.fTypes.fFloat3x2;
                    case 4: return *context.fTypes.fFloat4x2;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            case 3:
                switch (columns) {
                    case 2: return *context.fTypes.fFloat2x3;
                    case 3: return *context.fTypes.fFloat3x3;
                    case 4: return *context.fTypes.fFloat4x3;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            case 4:
                switch (columns) {
                    case 2: return *context.fTypes.fFloat2x4;
                    case 3: return *context.fTypes.fFloat3x4;
                    case 4: return *context.fTypes.fFloat4x4;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fHalf)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fHalf;
                    case 2: return *context.fTypes.fHalf2;
                    case 3: return *context.fTypes.fHalf3;
                    case 4: return *context.fTypes.fHalf4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            case 2:
                switch (columns) {
                    case 2: return *context.fTypes.fHalf2x2;
                    case 3: return *context.fTypes.fHalf3x2;
                    case 4: return *context.fTypes.fHalf4x2;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            case 3:
                switch (columns) {
                    case 2: return *context.fTypes.fHalf2x3;
                    case 3: return *context.fTypes.fHalf3x3;
                    case 4: return *context.fTypes.fHalf4x3;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            case 4:
                switch (columns) {
                    case 2: return *context.fTypes.fHalf2x4;
                    case 3: return *context.fTypes.fHalf3x4;
                    case 4: return *context.fTypes.fHalf4x4;
                    default: SK_ABORT("unsupported matrix column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fInt) || this->matches(*context.fTypes.fIntLiteral)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fInt;
                    case 2: return *context.fTypes.fInt2;
                    case 3: return *context.fTypes.fInt3;
                    case 4: return *context.fTypes.fInt4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fShort)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fShort;
                    case 2: return *context.fTypes.fShort2;
                    case 3: return *context.fTypes.fShort3;
                    case 4: return *context.fTypes.fShort4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fUInt)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fUInt;
                    case 2: return *context.fTypes.fUInt2;
                    case 3: return *context.fTypes.fUInt3;
                    case 4: return *context.fTypes.fUInt4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fUShort)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fUShort;
                    case 2: return *context.fTypes.fUShort2;
                    case 3: return *context.fTypes.fUShort3;
                    case 4: return *context.fTypes.fUShort4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    } else if (this->matches(*context.fTypes.fBool)) {
        switch (rows) {
            case 1:
                switch (columns) {
                    case 1: return *context.fTypes.fBool;
                    case 2: return *context.fTypes.fBool2;
                    case 3: return *context.fTypes.fBool3;
                    case 4: return *context.fTypes.fBool4;
                    default: SK_ABORT("unsupported vector column count (%d)", columns);
                }
            default: SK_ABORT("unsupported row count (%d)", rows);
        }
    }
    SkDEBUGFAILF("unsupported toCompound type %s", this->description().c_str());
    return *context.fTypes.fVoid;
}

const Type* Type::clone(const Context& context, SymbolTable* symbolTable) const {
    if (this->isInRootSymbolTable()) {
        return this;
    }
    if (!context.fConfig->isBuiltinCode() && this->isBuiltin()) {
        return this;
    }
    const Symbol* existingSymbol = symbolTable->find(this->name());
    if (existingSymbol != nullptr) {
        const Type* existingType = &existingSymbol->as<Type>();
        SkASSERT(existingType->typeKind() == this->typeKind());
        return existingType;
    }
    switch (this->typeKind()) {
        case TypeKind::kArray:
            return symbolTable->addArrayDimension(context, &this->componentType(), this->columns());
        case TypeKind::kStruct: {
            const std::string* name = symbolTable->takeOwnershipOfString(std::string(this->name()));
            SkSpan<const Field> fieldSpan = this->fields();
            return symbolTable->add(
                    context,
                    std::make_unique<StructType>(this->fPosition,
                                                 *name,
                                                 TArray<Field>(fieldSpan.data(), fieldSpan.size()),
                                                 this->structNestingDepth(),
                                                 this->isInterfaceBlock(),
                                                 context.fConfig->isBuiltinCode()));
        }
        default:
            SkDEBUGFAILF("don't know how to clone type '%s'", this->description().c_str());
            return nullptr;
    }
}

std::unique_ptr<Expression> Type::coerceExpression(std::unique_ptr<Expression> expr,
                                                   const Context& context) const {
    if (!expr || expr->isIncomplete(context)) {
        return nullptr;
    }
    if (expr->type().matches(*this)) {
        return expr;
    }

    const Position pos = expr->fPosition;
    const ProgramSettings& settings = context.fConfig->fSettings;
    if (!expr->coercionCost(*this).isPossible(settings.fAllowNarrowingConversions)) {
        std::string exp = this->displayName();
        std::string found = expr->type().displayName();
        context.fErrors->error(
                pos,
                take_rust_string(skia_rs_sksl_ir_type_format_coercion_error(
                        sv_ptr(exp), exp.size(), sv_ptr(found), found.size())));
        return nullptr;
    }

    if (this->isScalar()) {
        return ConstructorScalarCast::Make(context, pos, *this, std::move(expr));
    }
    if (this->isVector() || this->isMatrix()) {
        return ConstructorCompoundCast::Make(context, pos, *this, std::move(expr));
    }
    if (this->isArray()) {
        return ConstructorArrayCast::Make(context, pos, *this, std::move(expr));
    }
    std::string disp = this->displayName();
    context.fErrors->error(
            pos,
            take_rust_string(
                    skia_rs_sksl_ir_type_format_cannot_construct_error(sv_ptr(disp), disp.size())));
    return nullptr;
}

bool Type::isAllowedInES2(const Context& context) const {
    return !context.fConfig->strictES2Mode() || this->isAllowedInES2();
}

bool Type::checkForOutOfRangeLiteral(const Context& context, const Expression& expr) const {
    bool foundError = false;
    const Type& baseType = this->componentType();
    if (baseType.isNumber()) {
        const Expression* valueExpr = ConstantFolder::GetConstantValueForVariable(expr);
        if (valueExpr->supportsConstantValues() && !valueExpr->type().isUnsizedArray()) {
            int numSlots = valueExpr->type().slotCount();
            for (int slot = 0; slot < numSlots; ++slot) {
                std::optional<double> slotVal = valueExpr->getConstantValue(slot);
                if (slotVal.has_value() &&
                    baseType.checkForOutOfRangeLiteral(context, *slotVal, valueExpr->fPosition)) {
                    foundError = true;
                }
            }
        }
    }
    return foundError;
}

bool Type::checkForOutOfRangeLiteral(const Context& context, double value, Position pos) const {
    SkASSERT(this->isScalar());
    std::string disp = this->displayName();
    SimpleErrorCtx ctx{context.fErrors, pos};
    return skia_rs_sksl_ir_type_check_out_of_range_literal(
            static_cast<int8_t>(this->numberKind()),
            this->bitWidth(),
            value,
            sv_ptr(disp),
            disp.size(),
            simple_error_cb,
            &ctx);
}

bool Type::checkIfUsableInArray(const Context& context, Position arrayPos) const {
    std::string_view name = this->name();
    SimpleErrorCtx ctx{context.fErrors, arrayPos};
    return skia_rs_sksl_ir_type_check_usable_in_array(this->isArray(),
                                                      this->isVoid(),
                                                      this->isOpaque(),
                                                      this->isAtomic(),
                                                      sv_ptr(name),
                                                      name.size(),
                                                      simple_error_cb,
                                                      &ctx);
}

SKSL_INT Type::convertArraySize(const Context& context,
                                Position arrayPos,
                                std::unique_ptr<Expression> size) const {
    size = context.fTypes.fInt->coerceExpression(std::move(size), context);
    if (!size) {
        return 0;
    }
    SKSL_INT count;
    if (!ConstantFolder::GetConstantInt(*size, &count)) {
        context.fErrors->error(size->fPosition, "array size must be an integer");
        return 0;
    }
    return this->convertArraySize(context, arrayPos, size->fPosition, count);
}

SKSL_INT Type::convertArraySize(const Context& context,
                                Position arrayPos,
                                Position sizePos,
                                SKSL_INT size) const {
    std::string_view name = this->name();
    bool unsized = this->isOrContainsUnsizedArray();
    DualPosErrorCtx ctx{context.fErrors, arrayPos, sizePos};
    return skia_rs_sksl_ir_type_validate_array_size(this->isArray(),
                                                    this->isVoid(),
                                                    this->isOpaque(),
                                                    this->isAtomic(),
                                                    sv_ptr(name),
                                                    name.size(),
                                                    size,
                                                    unsized,
                                                    unsized ? 0 : this->slotCount(),
                                                    dual_pos_error_cb,
                                                    &ctx);
}

std::string Field::description() const {
    SkiaRsSkSLLayout fl = to_ffi_layout(fLayout);
    std::string disp = fType->displayName();
    return take_rust_string(skia_rs_sksl_ir_field_description(
            &fl, fModifierFlags.value(), sv_ptr(disp), disp.size(), sv_ptr(fName), fName.size()));
}

// ============================================================================
// SkSLTypeReference.cpp
// ============================================================================

bool TypeReference::VerifyType(const Context& context, const SkSL::Type* type, Position pos) {
    SimpleErrorCtx ctx{context.fErrors, pos};
    std::string_view name = type ? type->name() : std::string_view{};
    return skia_rs_sksl_ir_type_verify_reference(
            context.fConfig->isBuiltinCode(),
            type != nullptr,
            type ? (type->isGeneric() || type->isLiteral()) : false,
            type ? type->isAllowedInES2(context) : true,
            sv_ptr(name),
            name.size(),
            simple_error_cb,
            &ctx);
}

std::unique_ptr<TypeReference> TypeReference::Convert(const Context& context,
                                                      Position pos,
                                                      const Type* type) {
    return VerifyType(context, type, pos) ? TypeReference::Make(context, pos, type) : nullptr;
}

std::unique_ptr<TypeReference> TypeReference::Make(const Context& context,
                                                   Position pos,
                                                   const Type* type) {
    SkASSERT(type->isAllowedInES2(context));
    return std::make_unique<TypeReference>(context, pos, type);
}

// ============================================================================
// SkSLStructDefinition.cpp
// ============================================================================

std::unique_ptr<StructDefinition> StructDefinition::Convert(const Context& context,
                                                            Position pos,
                                                            std::string_view name,
                                                            TArray<Field> fields) {
    std::unique_ptr<Type> ownedType = Type::MakeStructType(context, pos, name,
                                                           std::move(fields),
                                                           /*interfaceBlock=*/false);
    const SkSL::Type* type = context.fSymbolTable->add(context, std::move(ownedType));
    return StructDefinition::Make(pos, *type);
}

std::unique_ptr<StructDefinition> StructDefinition::Make(Position pos, const Type& type) {
    return std::make_unique<SkSL::StructDefinition>(pos, type);
}

std::string StructDefinition::description() const {
    SkSpan<const Field> fields = this->type().fields();
    std::vector<std::string> typeDescs;
    typeDescs.reserve(fields.size());
    std::vector<SkiaRsSkSLStructFieldFormatDesc> descs;
    descs.reserve(fields.size());
    for (const auto& f : fields) {
        typeDescs.push_back(f.fType->description());
        const std::string& td = typeDescs.back();
        descs.push_back(SkiaRsSkSLStructFieldFormatDesc{
            to_ffi_layout(f.fLayout),
            f.fModifierFlags.value(),
            sv_ptr(td),
            td.size(),
            sv_ptr(f.fName),
            f.fName.size(),
        });
    }
    std::string_view sname = this->type().name();
    return take_rust_string(skia_rs_sksl_ir_struct_def_description(
            sv_ptr(sname), sname.size(), descs.data(), descs.size()));
}

// ============================================================================
// SkSLInterfaceBlock.cpp
// ============================================================================

InterfaceBlock::~InterfaceBlock() {
    if (fVariable) {
        fVariable->detachDeadInterfaceBlock();
    }
}

static std::optional<int> find_rt_adjust_index(SkSpan<const Field> fields) {
    for (size_t index = 0; index < fields.size(); ++index) {
        if (fields[index].fName == SkSL::Compiler::RTADJUST_NAME) {
            return static_cast<int>(index);
        }
    }
    return std::nullopt;
}

std::unique_ptr<InterfaceBlock> InterfaceBlock::Convert(const Context& context,
                                                        Position pos,
                                                        const Modifiers& modifiers,
                                                        std::string_view typeName,
                                                        TArray<Field> fields,
                                                        std::string_view varName,
                                                        int arraySize) {
    std::optional<int> rtAdjustIndex = find_rt_adjust_index(fields);
    bool hasRtAdjust = rtAdjustIndex.has_value();
    bool rtAdjustFloat4 = hasRtAdjust && fields[*rtAdjustIndex].fType->matches(*context.fTypes.fFloat4);
    Position rtPos = hasRtAdjust ? fields[*rtAdjustIndex].fPosition : pos;

    DualPosErrorCtx errCtx{context.fErrors, pos, rtPos};
    if (!skia_rs_sksl_ir_interface_block_validate(static_cast<int8_t>(context.fConfig->fKind),
                                                  hasRtAdjust,
                                                  rtAdjustFloat4,
                                                  dual_pos_error_cb,
                                                  &errCtx)) {
        return nullptr;
    }

    const Type* baseType = context.fSymbolTable->add(context,
                                                     Type::MakeStructType(context,
                                                                          pos,
                                                                          typeName,
                                                                          std::move(fields),
                                                                          /*interfaceBlock=*/true));
    const Type* type = baseType;
    if (arraySize > 0) {
        arraySize = type->convertArraySize(context, pos, pos, arraySize);
        if (!arraySize) {
            return nullptr;
        }
        type = context.fSymbolTable->addArrayDimension(context, type, arraySize);
    }

    VarDeclaration::ErrorCheck(context,
                               pos,
                               modifiers.fPosition,
                               modifiers.fLayout,
                               modifiers.fFlags,
                               type,
                               baseType,
                               VariableStorage::kGlobal);

    std::unique_ptr<SkSL::Variable> var = SkSL::Variable::Convert(context,
                                                                  pos,
                                                                  modifiers.fPosition,
                                                                  modifiers.fLayout,
                                                                  modifiers.fFlags,
                                                                  type,
                                                                  pos,
                                                                  varName,
                                                                  VariableStorage::kGlobal);
    return InterfaceBlock::Make(context,
                                pos,
                                context.fSymbolTable->takeOwnershipOfSymbol(std::move(var)));
}

std::unique_ptr<InterfaceBlock> InterfaceBlock::Make(const Context& context,
                                                     Position pos,
                                                     Variable* variable) {
    SkASSERT(ProgramConfig::IsFragment(context.fConfig->fKind) ||
             ProgramConfig::IsVertex(context.fConfig->fKind) ||
             ProgramConfig::IsCompute(context.fConfig->fKind));

    SkASSERT(variable->type().componentType().isInterfaceBlock());
    SkSpan<const Field> fields = variable->type().componentType().fields();

    if (variable->name().empty()) {
        for (size_t i = 0; i < fields.size(); ++i) {
            context.fSymbolTable->add(
                    context, std::make_unique<SkSL::FieldSymbol>(fields[i].fPosition, variable, i));
        }
    } else {
        context.fSymbolTable->addWithoutOwnership(context, variable);
    }

    return std::make_unique<SkSL::InterfaceBlock>(pos, variable);
}

std::string InterfaceBlock::description() const {
    const Type* structType = &this->var()->type();
    if (structType->isArray()) {
        structType = &structType->componentType();
    }
    SkSpan<const Field> fields = structType->fields();
    std::vector<std::string> fieldStrs;
    std::vector<const uint8_t*> fieldPtrs;
    std::vector<size_t> fieldLens;
    fieldStrs.reserve(fields.size());
    fieldPtrs.reserve(fields.size());
    fieldLens.reserve(fields.size());
    for (const auto& f : fields) {
        fieldStrs.push_back(f.description());
        fieldPtrs.push_back(sv_ptr(fieldStrs.back()));
        fieldLens.push_back(fieldStrs.back().size());
    }
    SkiaRsSkSLLayout fl = to_ffi_layout(this->var()->layout());
    std::string_view tname = this->typeName();
    std::string_view iname = this->instanceName();
    return take_rust_string(skia_rs_sksl_ir_interface_block_description(
            &fl,
            this->var()->modifierFlags().value(),
            sv_ptr(tname),
            tname.size(),
            fieldPtrs.data(),
            fieldLens.data(),
            fieldPtrs.size(),
            sv_ptr(iname),
            iname.size(),
            this->arraySize()));
}

// ============================================================================
// SkSLVariable.cpp
// ============================================================================

static constexpr Layout kDefaultLayout;

Variable::~Variable() {
    if (VarDeclaration* declaration = this->varDeclaration()) {
        declaration->detachDeadVariable();
    }
}

ExtendedVariable::~ExtendedVariable() {
    if (fInterfaceBlockElement) {
        fInterfaceBlockElement->detachDeadVariable();
    }
}

const Expression* Variable::initialValue() const {
    VarDeclaration* declaration = this->varDeclaration();
    return declaration ? declaration->value().get() : nullptr;
}

VarDeclaration* Variable::varDeclaration() const {
    if (!fDeclaringElement) {
        return nullptr;
    }
    SkASSERT(fDeclaringElement->is<VarDeclaration>() ||
             fDeclaringElement->is<GlobalVarDeclaration>());
    return fDeclaringElement->is<GlobalVarDeclaration>()
               ? &fDeclaringElement->as<GlobalVarDeclaration>().varDeclaration()
               : &fDeclaringElement->as<VarDeclaration>();
}

GlobalVarDeclaration* Variable::globalVarDeclaration() const {
    if (!fDeclaringElement) {
        return nullptr;
    }
    SkASSERT(fDeclaringElement->is<VarDeclaration>() ||
             fDeclaringElement->is<GlobalVarDeclaration>());
    return fDeclaringElement->is<GlobalVarDeclaration>()
               ? &fDeclaringElement->as<GlobalVarDeclaration>()
               : nullptr;
}

void Variable::setVarDeclaration(VarDeclaration* declaration) {
    SkASSERT(!fDeclaringElement || this == declaration->var());
    if (!fDeclaringElement) {
        fDeclaringElement = declaration;
    }
}

void Variable::setGlobalVarDeclaration(GlobalVarDeclaration* global) {
    SkASSERT(!fDeclaringElement || this == global->varDeclaration().var());
    fDeclaringElement = global;
}

const Layout& Variable::layout() const {
    return kDefaultLayout;
}

std::string_view ExtendedVariable::mangledName() const {
    return fMangledName.empty() ? this->name() : fMangledName;
}

std::unique_ptr<Variable> Variable::Convert(const Context& context,
                                            Position pos,
                                            Position modifiersPos,
                                            const Layout& layout,
                                            ModifierFlags flags,
                                            const Type* type,
                                            Position namePos,
                                            std::string_view name,
                                            Storage storage) {
    SkiaRsSkSLLayout fl = to_ffi_layout(layout);
    int32_t rawFlags = flags.value();
    SkiaRsSkSLIRString rustMangled{nullptr, 0, 0};
    DualPosErrorCtx errCtx{context.fErrors, pos, modifiersPos};

    int32_t mangleAction = skia_rs_sksl_ir_variable_convert_validate(
            static_cast<int8_t>(context.fConfig->fKind),
            &fl,
            &rawFlags,
            type->isUnsizedArray(),
            sv_ptr(name),
            name.size(),
            FindIntrinsicKind(name) != kNotIntrinsic,
            static_cast<int8_t>(storage),
            &rustMangled,
            dual_pos_error_cb,
            &errCtx);
    flags = ModifierFlags(static_cast<ModifierFlag>(rawFlags));

    std::string mangledName;
    if (mangleAction == 1) {
        mangledName = take_rust_string(rustMangled);
    } else if (mangleAction == 2) {
        mangledName = Mangler{}.uniqueName(name, context.fSymbolTable);
    }

    return Make(pos, modifiersPos, layout, flags, type, name, std::move(mangledName),
                context.fConfig->isBuiltinCode(), storage);
}

std::unique_ptr<Variable> Variable::Make(Position pos,
                                         Position modifiersPosition,
                                         const Layout& layout,
                                         ModifierFlags flags,
                                         const Type* type,
                                         std::string_view name,
                                         std::string mangledName,
                                         bool builtin,
                                         Variable::Storage storage) {
    SkASSERT(!(storage == Variable::Storage::kParameter &&
               (flags & (ModifierFlag::kOut | ModifierFlag::kIn)) == ModifierFlag::kIn));

    SkiaRsSkSLLayout fl = to_ffi_layout(layout);
    if (skia_rs_sksl_ir_variable_needs_extended(
                type->componentType().isInterfaceBlock(), !mangledName.empty(), &fl)) {
        return std::make_unique<ExtendedVariable>(pos,
                                                  modifiersPosition,
                                                  layout,
                                                  flags,
                                                  name,
                                                  type,
                                                  builtin,
                                                  storage,
                                                  std::move(mangledName));
    } else {
        return std::make_unique<Variable>(pos,
                                          modifiersPosition,
                                          flags,
                                          name,
                                          type,
                                          builtin,
                                          storage);
    }
}

Variable::ScratchVariable Variable::MakeScratchVariable(const Context& context,
                                                        Mangler& mangler,
                                                        std::string_view baseName,
                                                        const Type* type,
                                                        SymbolTable* symbolTable,
                                                        std::unique_ptr<Expression> initialValue) {
    if (type->isLiteral()) {
        SkDEBUGFAIL("found a $literal type in MakeScratchVariable");
        type = &type->scalarTypeForLiteral();
    }

    const std::string* name =
            symbolTable->takeOwnershipOfString(mangler.uniqueName(baseName, symbolTable));

    ScratchVariable result;
    auto var = std::make_unique<Variable>(initialValue ? initialValue->fPosition : Position(),
                                          /*modifiersPosition=*/Position(),
                                          ModifierFlag::kNone,
                                          name->c_str(),
                                          type,
                                          symbolTable->isBuiltin(),
                                          Variable::Storage::kLocal);

    int arraySize = 0;
    if (type->isArray()) {
        arraySize = type->columns();
        type = &type->componentType();
    }
    result.fVarDecl = VarDeclaration::Make(context, var.get(), type, arraySize,
                                           std::move(initialValue));
    result.fVarSymbol = symbolTable->add(context, std::move(var));
    return result;
}

// ============================================================================
// SkSLVariableReference.cpp
// ============================================================================

VariableReference::VariableReference(Position pos, const Variable* variable, RefKind refKind)
    : INHERITED(pos, kIRNodeKind, &variable->type())
    , fVariable(variable)
    , fRefKind(refKind) {
    SkASSERT(this->variable());
}

std::string VariableReference::description(OperatorPrecedence) const {
    return std::string(this->variable()->name());
}

void VariableReference::setRefKind(RefKind refKind) {
    fRefKind = refKind;
}

void VariableReference::setVariable(const Variable* variable) {
    fVariable = variable;
}

// ============================================================================
// SkSLVarDeclarations.cpp
// ============================================================================

std::string VarDeclaration::description() const {
    SkiaRsSkSLLayout fl = to_ffi_layout(this->var()->layout());
    std::string baseDesc = this->baseType().description();
    std::string_view vname = this->var()->name();
    std::string valDesc;
    bool hasVal = this->value() != nullptr;
    if (hasVal) {
        valDesc = this->value()->description();
    }
    return take_rust_string(skia_rs_sksl_ir_var_decl_description(
            &fl,
            this->var()->modifierFlags().value(),
            sv_ptr(baseDesc),
            baseDesc.size(),
            sv_ptr(vname),
            vname.size(),
            this->arraySize(),
            hasVal,
            hasVal ? sv_ptr(valDesc) : nullptr,
            valDesc.size()));
}

void VarDeclaration::ErrorCheck(const Context& context,
                                Position pos,
                                Position modifiersPosition,
                                const Layout& layout,
                                ModifierFlags modifierFlags,
                                const Type* type,
                                const Type* baseType,
                                Variable::Storage storage) {
    SkASSERT(type->isArray() ? baseType->matches(type->componentType())
                             : baseType->matches(*type));

    Position uniformErrPos = {};
    bool allowedInUniform = true;
    if (modifierFlags.isUniform() && !ProgramConfig::IsRuntimeEffect(context.fConfig->fKind)) {
        allowedInUniform = baseType->isAllowedInUniform(&uniformErrPos);
    }

    std::string baseDisp = baseType->displayName();
    const Type& comp = baseType->componentType();

    // Only query columns/rows when the base type actually has them (scalar/vector/matrix/array).
    int32_t baseCols = (baseType->isScalar() || baseType->isVector() ||
                        baseType->isMatrix() || baseType->isArray())
                               ? baseType->columns()
                               : -1;
    int32_t baseRows = (baseType->isScalar() || baseType->isVector() || baseType->isMatrix())
                               ? baseType->rows()
                               : -1;

    SkSpan<const Field> ibFields;
    std::vector<bool> ibUnsized;
    if (baseType->isInterfaceBlock()) {
        ibFields = baseType->fields();
        ibUnsized.reserve(ibFields.size());
        for (const Field& f : ibFields) {
            ibUnsized.push_back(f.fType->isUnsizedArray());
        }
    }

    // Use a contiguous uint8_t-compatible bool array for FFI (std::vector<bool> is bit-packed!).
    std::unique_ptr<bool[]> ibUnsizedBuf;
    if (!ibUnsized.empty()) {
        ibUnsizedBuf = std::make_unique<bool[]>(ibUnsized.size());
        for (size_t i = 0; i < ibUnsized.size(); ++i) {
            ibUnsizedBuf[i] = ibUnsized[i];
        }
    }

    SkiaRsSkSLVarDeclCheckInput inp{
        static_cast<int8_t>(context.fConfig->fKind),
        context.fConfig->isBuiltinCode(),
        to_ffi_layout(layout),
        modifierFlags.value(),
        static_cast<int8_t>(storage),
        type->isUnsizedArray(),
        static_cast<int8_t>(baseType->typeKind()),
        sv_ptr(baseDisp),
        baseDisp.size(),
        baseType->isScalar(),
        baseType->isVector(),
        baseType->isMatrix(),
        baseType->isStruct(),
        baseType->isInterfaceBlock(),
        baseType->isOpaque(),
        baseType->isAtomic(),
        baseType->isOrContainsAtomic(),
        baseType->isEffectChild(),
        baseType->isStorageTexture(),
        baseType->isReadOnlyTexture(),
        baseCols,
        baseRows,
        comp.isOpaque(),
        comp.isAtomic(),
        static_cast<int8_t>(comp.numberKind()),
        comp.bitWidth(),
        allowedInUniform,
        uniformErrPos.valid(),
    };

    struct VarDeclErrCtx {
        ErrorReporter* errors;
        Position varPos;
        Position modPos;
        Position uniformErrPos;
        SkSpan<const Field> ibFields;
    } errCtx{context.fErrors, pos, modifiersPosition, uniformErrPos, ibFields};

    auto errCb = [](void* rawCtx, int32_t posKind, size_t fieldIdx, const uint8_t* msg,
                    size_t len) {
        auto* c = static_cast<VarDeclErrCtx*>(rawCtx);
        Position p = c->varPos;
        switch (posKind) {
            case 0: p = c->varPos; break;
            case 1: p = c->modPos; break;
            case 3: p = c->uniformErrPos; break;
            case 4: p = c->ibFields[fieldIdx].fPosition; break;
            default: p = c->varPos; break;
        }
        c->errors->error(p, std::string_view(reinterpret_cast<const char*>(msg), len));
    };

    skia_rs_sksl_ir_var_decl_error_check(
            &inp, ibUnsizedBuf.get(), ibUnsized.size(), errCb, &errCtx);
}

bool VarDeclaration::ErrorCheckAndCoerce(const Context& context,
                                         const Variable& var,
                                         const Type* baseType,
                                         std::unique_ptr<Expression>& value) {
    if (baseType->matches(*context.fTypes.fInvalid)) {
        return false;
    }
    if (baseType->isVoid()) {
        context.fErrors->error(var.fPosition, "variables of type 'void' are not allowed");
        return false;
    }

    ErrorCheck(context, var.fPosition, var.modifiersPosition(), var.layout(), var.modifierFlags(),
               &var.type(), baseType, var.storage());

    std::string varTypeDisp = var.type().displayName();

    struct InitErrCtx {
        ErrorReporter* errors;
        Position varPos;
        Position valPos;
    };
    auto initErrCb = [](void* rawCtx, int32_t posKind, size_t, const uint8_t* msg, size_t len) {
        auto* c = static_cast<InitErrCtx*>(rawCtx);
        Position p = (posKind == 2) ? c->valPos : c->varPos;
        c->errors->error(p, std::string_view(reinterpret_cast<const char*>(msg), len));
    };

    if (value) {
        InitErrCtx ctx{context.fErrors, var.fPosition, value->fPosition};
        if (!skia_rs_sksl_ir_var_decl_check_pre_coerce_init(
                    true,
                    var.type().isOpaque(),
                    var.type().isOrContainsAtomic(),
                    var.type().isOrContainsArray(),
                    sv_ptr(varTypeDisp),
                    varTypeDisp.size(),
                    var.modifierFlags().value(),
                    static_cast<int8_t>(var.storage()),
                    context.fConfig->strictES2Mode(),
                    initErrCb,
                    &ctx)) {
            return false;
        }
        value = var.type().coerceExpression(std::move(value), context);
        if (!value) {
            return false;
        }
    }

    bool valueIsConst = value ? Analysis::IsConstantExpression(*value) : false;
    InitErrCtx postCtx{context.fErrors, var.fPosition, value ? value->fPosition : var.fPosition};
    if (!skia_rs_sksl_ir_var_decl_check_post_coerce(
                value != nullptr,
                valueIsConst,
                var.type().isOpaque(),
                sv_ptr(varTypeDisp),
                varTypeDisp.size(),
                var.modifierFlags().value(),
                static_cast<int8_t>(var.storage()),
                initErrCb,
                &postCtx)) {
        return false;
    }
    return true;
}

std::unique_ptr<VarDeclaration> VarDeclaration::Convert(const Context& context,
                                                        Position overallPos,
                                                        const Modifiers& modifiers,
                                                        const Type& type,
                                                        Position namePos,
                                                        std::string_view name,
                                                        VariableStorage storage,
                                                        std::unique_ptr<Expression> value) {
    SkASSERT(storage != VariableStorage::kParameter);

    std::unique_ptr<Variable> var = Variable::Convert(context,
                                                      overallPos,
                                                      modifiers.fPosition,
                                                      modifiers.fLayout,
                                                      modifiers.fFlags,
                                                      &type,
                                                      namePos,
                                                      name,
                                                      storage);
    if (!var) {
        return nullptr;
    }
    return VarDeclaration::Convert(context, std::move(var), std::move(value));
}

std::unique_ptr<VarDeclaration> VarDeclaration::Convert(const Context& context,
                                                        std::unique_ptr<Variable> var,
                                                        std::unique_ptr<Expression> value) {
    const Type* baseType = &var->type();
    int arraySize = 0;
    if (baseType->isArray()) {
        arraySize = baseType->columns();
        baseType = &baseType->componentType();
    }
    if (!ErrorCheckAndCoerce(context, *var, baseType, value)) {
        return nullptr;
    }
    std::unique_ptr<VarDeclaration> varDecl = VarDeclaration::Make(context, var.get(), baseType,
                                                                   arraySize, std::move(value));
    if (!varDecl) {
        return nullptr;
    }

    bool isGlobalOrIB = (var->storage() == Variable::Storage::kGlobal ||
                         var->storage() == Variable::Storage::kInterfaceBlock);
    bool alreadyDefined = isGlobalOrIB && (context.fSymbolTable->find(var->name()) != nullptr);
    bool isFloat4 = var->type().matches(*context.fTypes.fFloat4);
    std::string_view vname = var->name();
    SimpleErrorCtx errCtx{context.fErrors, var->fPosition};
    if (!skia_rs_sksl_ir_var_decl_check_global_name(
                static_cast<int8_t>(var->storage()),
                alreadyDefined,
                sv_ptr(vname),
                vname.size(),
                isFloat4,
                simple_error_cb,
                &errCtx)) {
        return nullptr;
    }

    context.fSymbolTable->add(context, std::move(var));
    return varDecl;
}

std::unique_ptr<VarDeclaration> VarDeclaration::Make(const Context& context,
                                                     Variable* var,
                                                     const Type* baseType,
                                                     int arraySize,
                                                     std::unique_ptr<Expression> value) {
    SkASSERT(!baseType->isArray());
    SkASSERT(var->storage() != Variable::Storage::kParameter);
    SkASSERT(!var->modifierFlags().isConst() || value);
    SkASSERT(!var->modifierFlags().isConst() || Analysis::IsConstantExpression(*value));
    SkASSERT(!(value && var->storage() == Variable::Storage::kGlobal &&
               !Analysis::IsConstantExpression(*value)));
    SkASSERT(!(var->storage() == Variable::Storage::kInterfaceBlock && var->type().isOpaque()));
    SkASSERT(!(var->storage() == Variable::Storage::kInterfaceBlock && value));
    SkASSERT(!(value && var->type().isOpaque()));
    SkASSERT(!(value && (var->modifierFlags() & ModifierFlag::kIn)));
    SkASSERT(!(value && var->modifierFlags().isUniform()));
    SkASSERT(!(value && var->type().isOrContainsArray() && context.fConfig->strictES2Mode()));

    auto result = std::make_unique<VarDeclaration>(var, baseType, arraySize, std::move(value));
    var->setVarDeclaration(result.get());
    return result;
}

// ============================================================================
// SkSLProgram.cpp
// ============================================================================

Program::Program(std::unique_ptr<std::string> source,
                 std::unique_ptr<ProgramConfig> config,
                 std::shared_ptr<Context> context,
                 std::vector<std::unique_ptr<ProgramElement>> elements,
                 std::unique_ptr<SymbolTable> symbols,
                 std::unique_ptr<Pool> pool)
        : fSource(std::move(source))
        , fConfig(std::move(config))
        , fContext(context)
        , fSymbols(std::move(symbols))
        , fPool(std::move(pool))
        , fOwnedElements(std::move(elements)) {
    fUsage = Analysis::GetUsage(*this);
}

Program::~Program() {
    AutoAttachPoolToThread attach(fPool.get());
    fOwnedElements.clear();
    fContext.reset();
    fSymbols.reset();
}

std::string Program::description() const {
    std::string_view ver = fConfig->versionDescription();
    std::vector<std::string> elemStrs;
    std::vector<const uint8_t*> elemPtrs;
    std::vector<size_t> elemLens;
    for (const ProgramElement* e : this->elements()) {
        elemStrs.push_back(e->description());
        elemPtrs.push_back(sv_ptr(elemStrs.back()));
        elemLens.push_back(elemStrs.back().size());
    }
    return take_rust_string(skia_rs_sksl_ir_program_description(
            sv_ptr(ver), ver.size(), elemPtrs.data(), elemLens.data(), elemPtrs.size()));
}

const FunctionDeclaration* Program::getFunction(const char* functionName) const {
    const Symbol* symbol = fSymbols->find(functionName);
    bool isFuncDecl = symbol && symbol->is<FunctionDeclaration>();
    bool hasDef = isFuncDecl && (symbol->as<FunctionDeclaration>().definition() != nullptr);
    if (skia_rs_sksl_ir_program_is_valid_function(symbol != nullptr, isFuncDecl, hasDef)) {
        return &symbol->as<FunctionDeclaration>();
    }
    return nullptr;
}

}  // namespace SkSL
