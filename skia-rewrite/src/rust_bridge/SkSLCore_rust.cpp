/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for core SkSL (`skia-rs-sksl-core`) + unified GPU codegen IR lowerer.

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkMutex.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/sksl/SkSLVersion.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTHash.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_core.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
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
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLChildCall.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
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
#include "src/sksl/ir/SkSLStructDefinition.h"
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

#include <algorithm>
#include <array>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace SkSL {

// ============================================================================
// 1. Lexer
// ============================================================================

Token Lexer::next() {
    uint8_t rawKind = 0;
    int32_t tokOffset = 0, tokLength = 0;
    skia_rs_sksl_lexer_next(
            skia_rs_sksl::sv_ptr(fText), fText.size(), &fOffset, &rawKind, &tokOffset, &tokLength);
    return Token(static_cast<Token::Kind>(rawKind), tokOffset, tokLength);
}

// ============================================================================
// 2. Operator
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
    const uint8_t* ptr = skia_rs_sksl_operator_tight_name(static_cast<uint8_t>(this->kind()), &len);
    if (!ptr) {
        SkUNREACHABLE;
    }
    return skia_rs_sksl::sv_from_raw(ptr, len);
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
    return skia_rs_sksl_operator_is_only_valid_for_integral_types(static_cast<uint8_t>(this->kind()));
}

bool Operator::isValidForMatrixOrVector() const {
    return skia_rs_sksl_operator_is_valid_for_matrix_or_vector(static_cast<uint8_t>(this->kind()));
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
// 3. Position, String, OutputStream
// ============================================================================

int Position::line(std::string_view source) const {
    SkASSERT(this->valid());
    if (fStartOffset == -1 || !source.data()) {
        return -1;
    }
    SkASSERT(fStartOffset <= (int)source.length());
    return skia_rs_sksl_position_line(fStartOffset, skia_rs_sksl::sv_ptr(source), source.length());
}

bool stod(std::string_view s, SKSL_FLOAT* value) {
    return skia_rs_sksl_stod(skia_rs_sksl::sv_ptr(s), s.size(), value);
}

bool stoi(std::string_view s, SKSL_INT* value) {
    return skia_rs_sksl_stoi(skia_rs_sksl::sv_ptr(s), s.size(), value);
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
// 4. Pool, ErrorReporter, Context, Mangler, SampleUsage, IntrinsicList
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

bool Pool::IsAttached() { return skia_rs_sksl_pool_is_attached(); }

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
    if (auto* memPool = reinterpret_cast<MemoryPool*>(skia_rs_sksl_pool_get_tls())) {
        return memPool->allocate(size);
    }
    return ::operator new(size);
}

void Pool::FreeMemory(void* ptr) {
    if (auto* memPool = reinterpret_cast<MemoryPool*>(skia_rs_sksl_pool_get_tls())) {
        memPool->release(ptr);
        return;
    }
    ::operator delete(ptr);
}

void ErrorReporter::error(Position position, std::string_view msg) {
    if (!skia_rs_sksl_should_report_error(skia_rs_sksl::sv_ptr(msg), msg.size())) {
        return;
    }
    ++fErrorCount;
    this->handleError(msg, position);
}

void TestingOnly_AbortErrorReporter::handleError(std::string_view msg, Position) {
    SK_ABORT("%.*s", (int)msg.length(), msg.data());
}

Context::Context(const BuiltinTypes& types, ErrorReporter& errors)
        : fTypes(types), fErrors(&errors) {
    SkASSERT(skia_rs_sksl_context_validate_lifecycle());
}

Context::~Context() { SkASSERT(skia_rs_sksl_context_validate_lifecycle()); }

static bool mangler_symbol_exists_cb(void* ctx, const uint8_t* name, size_t len) {
    return static_cast<SymbolTable*>(ctx)->find(skia_rs_sksl::sv_from_raw(name, len)) != nullptr;
}

std::string Mangler::uniqueName(std::string_view baseName, SymbolTable* symbolTable) {
    SkASSERT(symbolTable);
    char outBuf[256];
    int32_t counter = fCounter;
    size_t len = skia_rs_sksl_mangler_unique_name(&counter,
                                                  skia_rs_sksl::sv_ptr(baseName),
                                                  baseName.size(),
                                                  &mangler_symbol_exists_cb,
                                                  symbolTable,
                                                  reinterpret_cast<uint8_t*>(outBuf),
                                                  sizeof(outBuf));
    fCounter = counter;
    return std::string(outBuf, std::min(len, sizeof(outBuf)));
}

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

const IntrinsicMap& GetIntrinsicMap() {
    static const SkNoDestructor<IntrinsicMap> kAllIntrinsics([] {
        IntrinsicMap map;
        size_t count = skia_rs_sksl_intrinsic_count();
        for (size_t i = 0; i < count; ++i) {
            const uint8_t* namePtr = nullptr;
            size_t nameLen = 0;
            int8_t kind = -1;
            if (skia_rs_sksl_intrinsic_entry(i, &namePtr, &nameLen, &kind)) {
                map.set(skia_rs_sksl::sv_from_raw(namePtr, nameLen), static_cast<IntrinsicKind>(kind));
            }
        }
        return map;
    }());
    return *kAllIntrinsics;
}

IntrinsicKind FindIntrinsicKind(std::string_view functionName) {
    return static_cast<IntrinsicKind>(
            skia_rs_sksl_find_intrinsic_kind(skia_rs_sksl::sv_ptr(functionName), functionName.size()));
}

// ============================================================================
// 5. BuiltinTypes & Util
// ============================================================================

using BuiltinTypePtr = const std::unique_ptr<Type> BuiltinTypes::*;

static constexpr BuiltinTypePtr kAllBuiltinTypeMembers[112] = {
    &BuiltinTypes::fFloat, &BuiltinTypes::fFloat2, &BuiltinTypes::fFloat3, &BuiltinTypes::fFloat4,
    &BuiltinTypes::fHalf, &BuiltinTypes::fHalf2, &BuiltinTypes::fHalf3, &BuiltinTypes::fHalf4,
    &BuiltinTypes::fInt, &BuiltinTypes::fInt2, &BuiltinTypes::fInt3, &BuiltinTypes::fInt4,
    &BuiltinTypes::fUInt, &BuiltinTypes::fUInt2, &BuiltinTypes::fUInt3, &BuiltinTypes::fUInt4,
    &BuiltinTypes::fShort, &BuiltinTypes::fShort2, &BuiltinTypes::fShort3, &BuiltinTypes::fShort4,
    &BuiltinTypes::fUShort, &BuiltinTypes::fUShort2, &BuiltinTypes::fUShort3, &BuiltinTypes::fUShort4,
    &BuiltinTypes::fBool, &BuiltinTypes::fBool2, &BuiltinTypes::fBool3, &BuiltinTypes::fBool4,
    &BuiltinTypes::fInvalid, &BuiltinTypes::fPoison, &BuiltinTypes::fVoid, &BuiltinTypes::fFloatLiteral,
    &BuiltinTypes::fIntLiteral, &BuiltinTypes::fFloat2x2, &BuiltinTypes::fFloat2x3, &BuiltinTypes::fFloat2x4,
    &BuiltinTypes::fFloat3x2, &BuiltinTypes::fFloat3x3, &BuiltinTypes::fFloat3x4, &BuiltinTypes::fFloat4x2,
    &BuiltinTypes::fFloat4x3, &BuiltinTypes::fFloat4x4, &BuiltinTypes::fHalf2x2, &BuiltinTypes::fHalf2x3,
    &BuiltinTypes::fHalf2x4, &BuiltinTypes::fHalf3x2, &BuiltinTypes::fHalf3x3, &BuiltinTypes::fHalf3x4,
    &BuiltinTypes::fHalf4x2, &BuiltinTypes::fHalf4x3, &BuiltinTypes::fHalf4x4, &BuiltinTypes::fVec2,
    &BuiltinTypes::fVec3, &BuiltinTypes::fVec4, &BuiltinTypes::fIVec2, &BuiltinTypes::fIVec3,
    &BuiltinTypes::fIVec4, &BuiltinTypes::fUVec2, &BuiltinTypes::fUVec3, &BuiltinTypes::fUVec4,
    &BuiltinTypes::fBVec2, &BuiltinTypes::fBVec3, &BuiltinTypes::fBVec4, &BuiltinTypes::fMat2,
    &BuiltinTypes::fMat3, &BuiltinTypes::fMat4, &BuiltinTypes::fMat2x2, &BuiltinTypes::fMat2x3,
    &BuiltinTypes::fMat2x4, &BuiltinTypes::fMat3x2, &BuiltinTypes::fMat3x3, &BuiltinTypes::fMat3x4,
    &BuiltinTypes::fMat4x2, &BuiltinTypes::fMat4x3, &BuiltinTypes::fMat4x4, &BuiltinTypes::fTexture2D_sample,
    &BuiltinTypes::fTextureExternalOES, &BuiltinTypes::fTexture2DRect, &BuiltinTypes::fTexture2D,
    &BuiltinTypes::fReadOnlyTexture2D, &BuiltinTypes::fWriteOnlyTexture2D, &BuiltinTypes::fGenTexture2D,
    &BuiltinTypes::fReadableTexture2D, &BuiltinTypes::fWritableTexture2D, &BuiltinTypes::fSampler2D,
    &BuiltinTypes::fSamplerExternalOES, &BuiltinTypes::fSampler2DRect, &BuiltinTypes::fSampler,
    &BuiltinTypes::fSubpassInput, &BuiltinTypes::fSubpassInputMS, &BuiltinTypes::fGenType,
    &BuiltinTypes::fGenHType, &BuiltinTypes::fGenIType, &BuiltinTypes::fGenUType, &BuiltinTypes::fGenBType,
    &BuiltinTypes::fMat, &BuiltinTypes::fHMat, &BuiltinTypes::fSquareMat, &BuiltinTypes::fSquareHMat,
    &BuiltinTypes::fVec, &BuiltinTypes::fHVec, &BuiltinTypes::fIVec, &BuiltinTypes::fUVec,
    &BuiltinTypes::fSVec, &BuiltinTypes::fUSVec, &BuiltinTypes::fBVec, &BuiltinTypes::fSkCaps,
    &BuiltinTypes::fColorFilter, &BuiltinTypes::fShader, &BuiltinTypes::fBlender,
    &BuiltinTypes::fAtomicUInt, &BuiltinTypes::fAtomic_uint,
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
        case 0: return Type::MakeScalarType(spec.name, spec.abbrev,
                                            static_cast<Type::NumberKind>(spec.number_kind),
                                            spec.priority, spec.bit_width);
        case 1: return Type::MakeVectorType(spec.name, spec.abbrev,
                                            *builtin_type_by_id(self, spec.ref_type_id), spec.columns);
        case 2: return Type::MakeMatrixType(spec.name, spec.abbrev,
                                            *builtin_type_by_id(self, spec.ref_type_id),
                                            spec.columns, spec.rows);
        case 3: return Type::MakeSpecialType(spec.name, spec.abbrev,
                                             static_cast<Type::TypeKind>(spec.type_kind));
        case 4: return Type::MakeLiteralType(spec.name, *builtin_type_by_id(self, spec.ref_type_id),
                                             spec.priority);
        case 5: return Type::MakeAliasType(spec.name, *builtin_type_by_id(self, spec.ref_type_id));
        case 6: return Type::MakeTextureType(spec.name, static_cast<SpvDim_>(spec.spv_dim),
                                             spec.is_depth, spec.is_arrayed, spec.is_multisampled,
                                             static_cast<Type::TextureAccess>(spec.texture_access));
        case 7: return Type::MakeSamplerType(spec.name, *builtin_type_by_id(self, spec.ref_type_id));
        case 8: {
            std::array<const Type*, 16> memberPtrs{};
            SkASSERT(spec.generic_count <= memberPtrs.size());
            for (size_t i = 0; i < spec.generic_count; ++i) {
                memberPtrs[i] = builtin_type_by_id(self, spec.generic_types[i]);
            }
            return Type::MakeGenericType(spec.name,
                                         SkSpan<const Type* const>(memberPtrs.data(), spec.generic_count),
                                         builtin_type_by_id(self, spec.ref_type_id));
        }
        case 9: return Type::MakeAtomicType(spec.name, spec.abbrev);
        default: SkUNREACHABLE;
    }
}

const BuiltinTypes& BuiltinTypes::Get() {
    static SkNoDestructor<BuiltinTypes> sBuiltinTypes;
    return *sBuiltinTypes;
}

#define BT(n) make_builtin_type_from_rust(n, *this)
BuiltinTypes::BuiltinTypes()
        : fFloat(BT(0)), fFloat2(BT(1)), fFloat3(BT(2)), fFloat4(BT(3))
        , fHalf(BT(4)), fHalf2(BT(5)), fHalf3(BT(6)), fHalf4(BT(7))
        , fInt(BT(8)), fInt2(BT(9)), fInt3(BT(10)), fInt4(BT(11))
        , fUInt(BT(12)), fUInt2(BT(13)), fUInt3(BT(14)), fUInt4(BT(15))
        , fShort(BT(16)), fShort2(BT(17)), fShort3(BT(18)), fShort4(BT(19))
        , fUShort(BT(20)), fUShort2(BT(21)), fUShort3(BT(22)), fUShort4(BT(23))
        , fBool(BT(24)), fBool2(BT(25)), fBool3(BT(26)), fBool4(BT(27))
        , fInvalid(BT(28)), fPoison(BT(29)), fVoid(BT(30)), fFloatLiteral(BT(31))
        , fIntLiteral(BT(32)), fFloat2x2(BT(33)), fFloat2x3(BT(34)), fFloat2x4(BT(35))
        , fFloat3x2(BT(36)), fFloat3x3(BT(37)), fFloat3x4(BT(38)), fFloat4x2(BT(39))
        , fFloat4x3(BT(40)), fFloat4x4(BT(41)), fHalf2x2(BT(42)), fHalf2x3(BT(43))
        , fHalf2x4(BT(44)), fHalf3x2(BT(45)), fHalf3x3(BT(46)), fHalf3x4(BT(47))
        , fHalf4x2(BT(48)), fHalf4x3(BT(49)), fHalf4x4(BT(50)), fVec2(BT(51))
        , fVec3(BT(52)), fVec4(BT(53)), fIVec2(BT(54)), fIVec3(BT(55))
        , fIVec4(BT(56)), fUVec2(BT(57)), fUVec3(BT(58)), fUVec4(BT(59))
        , fBVec2(BT(60)), fBVec3(BT(61)), fBVec4(BT(62)), fMat2(BT(63))
        , fMat3(BT(64)), fMat4(BT(65)), fMat2x2(BT(66)), fMat2x3(BT(67))
        , fMat2x4(BT(68)), fMat3x2(BT(69)), fMat3x3(BT(70)), fMat3x4(BT(71))
        , fMat4x2(BT(72)), fMat4x3(BT(73)), fMat4x4(BT(74)), fTexture2D_sample(BT(75))
        , fTextureExternalOES(BT(76)), fTexture2DRect(BT(77)), fTexture2D(BT(78))
        , fReadOnlyTexture2D(BT(79)), fWriteOnlyTexture2D(BT(80)), fGenTexture2D(BT(81))
        , fReadableTexture2D(BT(82)), fWritableTexture2D(BT(83)), fSampler2D(BT(84))
        , fSamplerExternalOES(BT(85)), fSampler2DRect(BT(86)), fSampler(BT(87))
        , fSubpassInput(BT(88)), fSubpassInputMS(BT(89)), fGenType(BT(90))
        , fGenHType(BT(91)), fGenIType(BT(92)), fGenUType(BT(93)), fGenBType(BT(94))
        , fMat(BT(95)), fHMat(BT(96)), fSquareMat(BT(97)), fSquareHMat(BT(98))
        , fVec(BT(99)), fHVec(BT(100)), fIVec(BT(101)), fUVec(BT(102))
        , fSVec(BT(103)), fUSVec(BT(104)), fBVec(BT(105)), fSkCaps(BT(106))
        , fColorFilter(BT(107)), fShader(BT(108)), fBlender(BT(109))
        , fAtomicUInt(BT(110)), fAtomic_uint(BT(111)) {
    SkASSERT(skia_rs_sksl_builtin_type_count() == std::size(kAllBuiltinTypeMembers));
}
#undef BT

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
    for (uint8_t id = 0; id < std::size(kAllBuiltinTypeMembers); ++id) {
        int8_t skslType = 0;
        if (skia_rs_sksl_builtin_type_to_sksl_type(id, &skslType) &&
            type.matches(*builtin_type_by_id(context.fTypes, id))) {
            *outType = static_cast<SkSLType>(skslType);
            return true;
        }
    }
    return false;
}

// ============================================================================
// 6. Module & ModuleLoader
// ============================================================================

const char* ModuleTypeToString(ModuleType type) {
    return skia_rs_sksl_module_type_to_string(static_cast<int8_t>(type));
}

struct ModuleLoader::Impl {
    Impl() { this->makeRootSymbolTable(); }
    void makeRootSymbolTable();
    SkMutex fMutex;
    std::unique_ptr<const Module> fRootModule, fSharedModule, fGPUModule, fVertexModule,
            fFragmentModule, fComputeModule, fGraphiteVertexModule, fGraphiteFragmentModule,
            fPublicModule, fRuntimeShaderModule;
};

ModuleLoader ModuleLoader::Get() {
    static SkNoDestructor<ModuleLoader::Impl> sModuleLoaderImpl;
    return ModuleLoader(*sModuleLoaderImpl);
}

ModuleLoader::ModuleLoader() : fLocalImpl(std::make_unique<Impl>()), fModuleLoader(*fLocalImpl) {
    fModuleLoader->fMutex.acquire();
}

ModuleLoader::ModuleLoader(ModuleLoader::Impl& m) : fLocalImpl(nullptr), fModuleLoader(m) {
    fModuleLoader->fMutex.acquire();
}

ModuleLoader::~ModuleLoader() { fModuleLoader->fMutex.release(); }

static std::unique_ptr<Module> compile_and_shrink(SkSL::Compiler* compiler,
                                                  ModuleType moduleType,
                                                  const Module* parent) {
    int8_t rawKind = skia_rs_sksl_module_program_kind(static_cast<int8_t>(moduleType));
    SkASSERT(rawKind >= 0);
    const char* filename = skia_rs_sksl_module_filename(static_cast<int8_t>(moduleType));
    std::unique_ptr<Module> m = compiler->compileModule(static_cast<ProgramKind>(rawKind),
                                                        moduleType,
                                                        GetModuleData(moduleType, filename),
                                                        parent,
                                                        /*shouldInline=*/true);
    if (!m) {
        SK_ABORT("Unable to load module %s", ModuleTypeToString(moduleType));
    }
    m->fElements.erase(
            std::remove_if(m->fElements.begin(), m->fElements.end(),
                           [](const std::unique_ptr<ProgramElement>& element) {
                               uint8_t action = skia_rs_sksl_module_classify_element(
                                       static_cast<int32_t>(element->kind()));
                               if (action > 1) {
                                   SkDEBUGFAILF("Unsupported element: %s\n",
                                                element->description().c_str());
                               }
                               return action == 1;
                           }),
            m->fElements.end());
    m->fElements.shrink_to_fit();
    return m;
}

const Module* ModuleLoader::rootModule() { return fModuleLoader->fRootModule.get(); }

void ModuleLoader::addPublicTypeAliases(const SkSL::Module* module) {
    const BuiltinTypes& types = BuiltinTypes::Get();
    SymbolTable* symbols = module->fSymbols.get();
    size_t n = 0;
    const uint8_t* aliasIds = skia_rs_sksl_public_type_aliases(&n);
    for (size_t i = 0; i < n; ++i) {
        symbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, aliasIds[i]));
    }
    const uint8_t* privIds = skia_rs_sksl_private_types(&n);
    for (size_t i = 0; i < n; ++i) {
        symbols->inject(Type::MakeAliasType(builtin_type_by_id(types, privIds[i])->name(),
                                            *types.fInvalid));
    }
}

const Module* ModuleLoader::loadPublicModule(SkSL::Compiler* compiler) {
    if (!fModuleLoader->fPublicModule) {
        fModuleLoader->fPublicModule =
                compile_and_shrink(compiler, ModuleType::sksl_public, this->loadSharedModule(compiler));
        this->addPublicTypeAliases(fModuleLoader->fPublicModule.get());
    }
    return fModuleLoader->fPublicModule.get();
}

#define DEFINE_LOADER(FnName, Slot, ModType, ParentCall)                                   \
    const Module* ModuleLoader::FnName(SkSL::Compiler* compiler) {                         \
        if (!fModuleLoader->Slot) {                                                        \
            fModuleLoader->Slot = compile_and_shrink(compiler, ModuleType::ModType, ParentCall); \
        }                                                                                  \
        return fModuleLoader->Slot.get();                                                  \
    }
DEFINE_LOADER(loadPrivateRTShaderModule, fRuntimeShaderModule, sksl_rt_shader, this->loadPublicModule(compiler))
DEFINE_LOADER(loadSharedModule, fSharedModule, sksl_shared, this->rootModule())
DEFINE_LOADER(loadGPUModule, fGPUModule, sksl_gpu, this->loadSharedModule(compiler))
DEFINE_LOADER(loadFragmentModule, fFragmentModule, sksl_frag, this->loadGPUModule(compiler))
DEFINE_LOADER(loadVertexModule, fVertexModule, sksl_vert, this->loadGPUModule(compiler))
DEFINE_LOADER(loadComputeModule, fComputeModule, sksl_compute, this->loadGPUModule(compiler))
DEFINE_LOADER(loadGraphiteFragmentModule, fGraphiteFragmentModule, sksl_graphite_frag, this->loadFragmentModule(compiler))
DEFINE_LOADER(loadGraphiteVertexModule, fGraphiteVertexModule, sksl_graphite_vert, this->loadVertexModule(compiler))
#undef DEFINE_LOADER

void ModuleLoader::Impl::makeRootSymbolTable() {
    auto rootModule = std::make_unique<Module>();
    rootModule->fSymbols = std::make_unique<SymbolTable>(/*builtin=*/true);
    const BuiltinTypes& types = BuiltinTypes::Get();
    size_t n = 0;
    const uint8_t* rootIds = skia_rs_sksl_root_types(&n);
    for (size_t i = 0; i < n; ++i) {
        rootModule->fSymbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, rootIds[i]));
    }
    const uint8_t* privIds = skia_rs_sksl_private_types(&n);
    for (size_t i = 0; i < n; ++i) {
        rootModule->fSymbols->addWithoutOwnershipOrDie(builtin_type_by_id(types, privIds[i]));
    }
    rootModule->fSymbols->addOrDie(Variable::Make(Position(), Position(), Layout{},
                                                  ModifierFlag::kNone, types.fSkCaps.get(),
                                                  "sk_Caps", "", /*builtin=*/false,
                                                  Variable::Storage::kGlobal));
    fRootModule = std::move(rootModule);
}

}  // namespace SkSL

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

// ============================================================================
// 7. Unified GPU Codegen IR Lowerer (GLSL, PipelineStage, Metal, SPIR-V, WGSL)
// ============================================================================

namespace skia_rs_sksl {

namespace {

class UnifiedCodegenLowerer {
public:
    UnifiedCodegenLowerer(const SkSL::Program& program,
                          const SkSL::ShaderCaps* caps,
                          uint32_t modeFlags,
                          void* rustProg)
            : fProgram(program)
            , fContext(*program.fContext)
            , fTypes(program.fContext->fTypes)
            , fCaps(caps)
            , fMode(modeFlags)
            , fRustProg(rustProg) {}

    void lowerAll(const SkSL::Analysis::SpecializationInfo* specInfo) {
        if (fMode & kLowerSpirv) {
            this->lowerBuiltins();
        }
        for (const SkSL::ProgramElement* e : fProgram.fSharedElements) {
            this->lowerElement(*e, /*isShared=*/true);
        }
        for (const std::unique_ptr<SkSL::ProgramElement>& e : fProgram.fOwnedElements) {
            this->lowerElement(*e, /*isShared=*/false);
        }
        if ((fMode & kLowerStage) && fProgram.usage()) {
            for (const auto& [var, counts] : fProgram.usage()->fVariableCounts) {
                if (counts.fVarExists) {
                    std::string_view n = var->name();
                    skia_rs_sksl_cg_add_usage_var_name(fRustProg, sv_ptr(n), n.size());
                }
            }
        }
        if (specInfo) {
            this->lowerSpecializations(*specInfo);
        }
    }

private:
    uint8_t classifyBuiltinType(const SkSL::Type& t) const {
        if (t.matches(*fTypes.fFloat)) return 1;
        if (t.matches(*fTypes.fHalf)) return 2;
        if (t.matches(*fTypes.fInt)) return 3;
        if (t.matches(*fTypes.fShort)) return 4;
        if (t.matches(*fTypes.fUInt)) return 5;
        if (t.matches(*fTypes.fUShort)) return 6;
        if (t.matches(*fTypes.fBool)) return 7;
        if (t.matches(*fTypes.fFloatLiteral)) return 8;
        if (t.matches(*fTypes.fIntLiteral)) return 9;
        if (t.matches(*fTypes.fSamplerExternalOES)) return 10;
        if (t.matches(*fTypes.fSampler2DRect)) return 11;
        if (t.matches(*fTypes.fHalf4)) return 12;
        if (t.matches(*fTypes.fFloat2)) return 13;
        if (t.matches(*fTypes.fAtomicUInt)) return 14;
        if (t.matches(*fTypes.fWriteOnlyTexture2D)) return 15;
        if (t.matches(*fTypes.fReadOnlyTexture2D)) return 16;
        return 0;
    }

    uint32_t findBuiltinVar(const char* name) {
        if (!fProgram.fSymbols) return kInvalidId;
        if (const SkSL::Symbol* sym = fProgram.fSymbols->find(name)) {
            if (sym->is<SkSL::Variable>()) return this->lowerVar(&sym->as<SkSL::Variable>());
        }
        return kInvalidId;
    }

    void lowerBuiltins() {
        CgBuiltinIds b{};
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
        b.frag_color_var = this->findBuiltinVar("sk_FragColor");
        b.frag_coord_var = this->findBuiltinVar("sk_FragCoord");
        b.clockwise_var = this->findBuiltinVar("sk_Clockwise");
        b.secondary_frag_color_var = this->findBuiltinVar("sk_SecondaryFragColor");
        b.clockwise_decl = kInvalidId;
        if (fCaps && fCaps->fMustDeclareFragmentFrontFacing && fProgram.fSymbols) {
            if (const SkSL::Symbol* cw = fProgram.fSymbols->findBuiltinSymbol("sk_Clockwise")) {
                if (cw->is<SkSL::Variable>()) {
                    if (const SkSL::VarDeclaration* vd = cw->as<SkSL::Variable>().varDeclaration()) {
                        b.clockwise_decl = this->lowerStmt(*vd);
                    }
                }
            }
        }
        skia_rs_sksl_cg_set_builtins(fRustProg, &b);
    }

    uint32_t lowerType(const SkSL::Type* type) {
        if (const uint32_t* existing = fTypeMap.find(type)) {
            return *existing;
        }
        const SkSL::Type& res = type->resolve();
        uint32_t resolvedId = (&res != type) ? this->lowerType(&res) : kInvalidId;
        const SkSL::Type& resScalar = res.scalarTypeForLiteral();
        uint32_t resolvedScalarId = (&resScalar != type) ? this->lowerType(&resScalar) : kInvalidId;
        const SkSL::Type& comp = type->componentType();
        uint32_t compId = (&comp != type) ? this->lowerType(&comp) : kInvalidId;
        uint32_t texTypeId = type->isSampler() ? this->lowerType(&type->textureType()) : kInvalidId;
        uint32_t colTypeId = (fMode & kLowerWgsl) && type->isMatrix()
                                     ? this->lowerType(&type->columnType(fContext))
                                     : kInvalidId;

        std::vector<CgFieldDesc> fieldDescs;
        if (type->isStruct()) {
            const SkSpan<const SkSL::Field> fields = type->fields();
            fieldDescs.reserve(fields.size());
            for (const SkSL::Field& f : fields) {
                uint32_t fTypeId = this->lowerType(f.fType);
                fieldDescs.push_back(CgFieldDesc{
                    sv_ptr(f.fName), f.fName.size(), pack_pos(f.fPosition),
                    pack_layout(f.fLayout), f.fModifierFlags.value(), fTypeId,
                });
            }
        }

        const bool isTex = type->typeKind() == SkSL::Type::TypeKind::kTexture;
        const bool isTexOrSampler = type->isSampler() || isTex;
        std::string_view name = type->name();
        std::string displayName = type->displayName();
        const char* abbrev = (fMode & kLowerWgsl) ? type->abbreviatedName() : nullptr;

        CgTypeDesc desc{};
        desc.name_ptr = sv_ptr(name);
        desc.name_len = name.size();
        desc.display_name_ptr = sv_ptr(displayName);
        desc.display_name_len = displayName.size();
        desc.abbreviated_name_ptr = reinterpret_cast<const uint8_t*>(abbrev);
        desc.abbreviated_name_len = abbrev ? std::strlen(abbrev) : 0;
        desc.slot_count = (fMode & (kLowerMetal | kLowerWgsl)) ? type->slotCount() : 0;
        desc.pos = pack_pos(type->fPosition);
        desc.resolved_type = resolvedId;
        desc.resolved_scalar_type = resolvedScalarId;
        desc.component_type = compId;
        desc.texture_type = texTypeId;
        desc.column_type = colTypeId;
        desc.columns = (type->isScalar() || type->isVector() || type->isMatrix() || type->isArray())
                               ? type->columns() : 1;
        desc.rows = (type->isScalar() || type->isVector() || type->isMatrix()) ? type->rows() : 1;
        desc.bit_width = (fMode & kLowerSpirv) ? type->bitWidth() : 0;
        desc.dimensions = isTexOrSampler ? static_cast<int32_t>(type->dimensions())
                                         : static_cast<int32_t>(SpvDimMax);
        desc.type_kind = static_cast<int8_t>(type->typeKind());
        desc.number_kind = static_cast<int8_t>(type->numberKind());
        desc.texture_access = (fMode & kLowerSpirv)
                                      ? (isTexOrSampler ? static_cast<int8_t>(type->textureAccess()) : 0)
                                      : (isTex ? static_cast<int8_t>(type->textureAccess())
                                               : static_cast<int8_t>(SkSL::Type::TextureAccess::kSample));
        desc.builtin_tag = (fMode & (kLowerGlsl | kLowerMetal | kLowerWgsl))
                                   ? this->classifyBuiltinType(*type) : 0;
        desc.is_effect_child = type->isEffectChild();
        desc.is_opaque = type->isOpaque();
        desc.high_precision = type->highPrecision();
        desc.is_interface_block = type->isInterfaceBlock();
        desc.is_depth = isTexOrSampler && type->isDepth();
        desc.is_arrayed_texture = isTexOrSampler && type->isArrayedTexture();
        desc.is_multisampled = isTexOrSampler && type->isMultisampled();

        uint32_t id = skia_rs_sksl_cg_add_type(fRustProg, &desc, fieldDescs.data(), fieldDescs.size());
        fTypeMap.set(type, id);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable* var) {
        if (const uint32_t* existing = fVarMap.find(var)) {
            return *existing;
        }
        uint32_t typeId = this->lowerType(&var->type());
        uint32_t ibTypeId = kInvalidId;
        if ((fMode & kLowerWgsl) && var->interfaceBlock()) {
            ibTypeId = this->lowerType(&var->interfaceBlock()->var()->type().componentType());
        }
        std::string_view name = var->name();
        std::string mangled = (fMode & kLowerSpirv) ? std::string() : std::string(var->mangledName());
        CgVarDesc desc{};
        desc.name_ptr = sv_ptr(name);
        desc.name_len = name.size();
        desc.mangled_name_ptr = sv_ptr(mangled);
        desc.mangled_name_len = mangled.size();
        desc.pos = pack_pos(var->fPosition);
        desc.var_decl_pos = var->varDeclaration() ? pack_pos(var->varDeclaration()->position())
                                                  : pack_pos(var->fPosition);
        desc.layout = pack_layout(var->layout());
        desc.type_id = typeId;
        desc.interface_block_type = ibTypeId;
        desc.modifier_flags = var->modifierFlags().value();
        desc.write_count = -1;
        if ((fMode & kLowerWgsl) && fProgram.fUsage) {
            const auto* counts = fProgram.fUsage->fVariableCounts.find(var);
            desc.write_count = counts ? counts->fWrite : 0;
        }
        desc.storage = static_cast<int8_t>(var->storage());
        desc.is_builtin = var->isBuiltin();

        uint32_t id = skia_rs_sksl_cg_add_var(fRustProg, &desc);
        fVarMap.set(var, id);
        if ((fMode & kLowerWgsl) && var->modifierFlags().isConst()) {
            if (const SkSL::Expression* init = var->initialValue()) {
                skia_rs_sksl_cg_set_var_init(fRustProg, id, this->lowerExpr(*init));
            }
        }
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
        const SkSL::Variable* inColorParam =
                (fMode & (kLowerGlsl | kLowerStage)) ? decl->getMainInputColorParameter() : nullptr;
        const SkSL::Variable* dstColorParam =
                (fMode & (kLowerGlsl | kLowerStage)) ? decl->getMainDestColorParameter() : nullptr;

        std::string_view name = decl->name();
        std::string mangled = decl->mangledName();
        std::string description = (fMode & kLowerSpirv) ? decl->description() : std::string();
        CgFuncDeclDesc desc{};
        desc.name_ptr = sv_ptr(name);
        desc.name_len = name.size();
        desc.mangled_name_ptr = sv_ptr(mangled);
        desc.mangled_name_len = mangled.size();
        desc.description_ptr = sv_ptr(description);
        desc.description_len = description.size();
        desc.pos = pack_pos(decl->fPosition);
        desc.return_type = retTypeId;
        desc.modifier_flags = decl->modifierFlags().value();
        desc.main_coords_param = coordsParam ? this->lowerVar(coordsParam) : kInvalidId;
        desc.main_input_color_param = inColorParam ? this->lowerVar(inColorParam) : kInvalidId;
        desc.main_dest_color_param = dstColorParam ? this->lowerVar(dstColorParam) : kInvalidId;
        desc.module_type = static_cast<int8_t>(decl->moduleType());
        desc.intrinsic_kind = static_cast<int8_t>(decl->intrinsicKind());
        desc.is_main = decl->isMain();
        desc.has_definition = (decl->definition() != nullptr);

        uint32_t id = skia_rs_sksl_cg_add_func(fRustProg, &desc, paramIds.data(), paramIds.size());
        fFuncMap.set(decl, id);
        return id;
    }

    uint32_t lowerExpr(const SkSL::Expression& expr) {
        if ((fMode & kLowerSpirv) && expr.is<SkSL::Setting>()) {
            return this->lowerExpr(*expr.as<SkSL::Setting>().toLiteral(*fCaps));
        }
        CgExprDesc desc{};
        desc.expr_type = this->lowerType(&expr.type());
        desc.pos = pack_pos(expr.position());

        constexpr size_t kSmallChildren = 8;
        uint32_t smallChildren[kSmallChildren];
        size_t smallChildCount = 0;
        std::vector<uint32_t> largeChildren;
        int8_t swizzleBuf[4];
        size_t swizzleLen = 0;
        const SkSL::FunctionCall* callStablePtr = nullptr;

        auto lowerArgs = [&](const auto& span) {
            const size_t n = static_cast<size_t>(span.size());
            if (n <= kSmallChildren) {
                for (const auto& arg : span) {
                    smallChildren[smallChildCount++] = this->lowerExpr(*arg);
                }
            } else {
                largeChildren.reserve(n);
                for (const auto& arg : span) {
                    largeChildren.push_back(this->lowerExpr(*arg));
                }
            }
        };

        const bool isSpirv = (fMode & kLowerSpirv) != 0;
        bool isCtc = false;

        switch (expr.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const auto& b = expr.as<SkSL::BinaryExpression>();
                desc.kind = CgExprKind_Binary;
                desc.op = static_cast<uint8_t>(b.getOperator().kind());
                desc.a = this->lowerExpr(*b.left());
                desc.b = this->lowerExpr(*b.right());
                if ((fMode & kLowerGlsl) && fCaps && !fCaps->fCanUseFragCoord &&
                    SkSL::ProgramConfig::IsVertex(fProgram.fConfig->fKind) &&
                    b.getOperator().isAssignment()) {
                    desc.flag = SkSL::Analysis::ContainsRTAdjust(*b.right());
                }
                break;
            }
            case SkSL::Expression::Kind::kChildCall: {
                const auto& c = expr.as<SkSL::ChildCall>();
                desc.kind = CgExprKind_ChildCall;
                desc.aux_type_or_func = this->lowerVar(&c.child());
                lowerArgs(c.arguments());
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray:
            case SkSL::Expression::Kind::kConstructorStruct:
            case SkSL::Expression::Kind::kConstructorCompound: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = expr.kind() == SkSL::Expression::Kind::kConstructorArray
                                    ? CgExprKind_ConstructorArray
                                    : (expr.kind() == SkSL::Expression::Kind::kConstructorStruct
                                               ? CgExprKind_ConstructorStruct
                                               : CgExprKind_ConstructorCompound);
                desc.aux_type_or_func = this->lowerType(&c.type());
                auto span = c.argumentSpan();
                lowerArgs(span);
                if (isSpirv) {
                    isCtc = true;
                    const uint32_t* kidsPtr =
                            largeChildren.empty() ? smallChildren : largeChildren.data();
                    const size_t kidsLen =
                            largeChildren.empty() ? smallChildCount : largeChildren.size();
                    for (size_t i = 0; i < kidsLen; ++i) {
                        if (!fExprIsCtc[kidsPtr[i]]) {
                            isCtc = false;
                            break;
                        }
                    }
                    desc.is_compile_time_constant = isCtc;
                    desc.has_constant_value = isCtc;
                }
                if ((fMode & kLowerGlsl) && expr.is<SkSL::ConstructorCompound>() &&
                    c.type().isMatrix() && span.size() == 1 &&
                    span.front()->type().isVector() && span.front()->type().columns() == 4) {
                    desc.flag = SkSL::Analysis::IsTrivialExpression(*span.front());
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArrayCast:
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix:
            case SkSL::Expression::Kind::kConstructorSplat:
            case SkSL::Expression::Kind::kConstructorMatrixResize:
            case SkSL::Expression::Kind::kConstructorScalarCast:
            case SkSL::Expression::Kind::kConstructorCompoundCast: {
                const auto& c = expr.asAnyConstructor();
                bool ctcEligible = false;
                switch (expr.kind()) {
                    case SkSL::Expression::Kind::kConstructorArrayCast: desc.kind = CgExprKind_ConstructorArrayCast; break;
                    case SkSL::Expression::Kind::kConstructorDiagonalMatrix: desc.kind = CgExprKind_ConstructorDiagonalMatrix; ctcEligible = true; break;
                    case SkSL::Expression::Kind::kConstructorSplat: desc.kind = CgExprKind_ConstructorSplat; ctcEligible = true; break;
                    case SkSL::Expression::Kind::kConstructorMatrixResize: desc.kind = CgExprKind_ConstructorMatrixResize; ctcEligible = true; break;
                    case SkSL::Expression::Kind::kConstructorScalarCast: desc.kind = CgExprKind_ConstructorScalarCast; break;
                    default: desc.kind = CgExprKind_ConstructorCompoundCast; break;
                }
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argumentSpan().front());
                if (isSpirv && ctcEligible) {
                    isCtc = fExprIsCtc[desc.a] != 0;
                    desc.is_compile_time_constant = isCtc;
                    desc.has_constant_value = isCtc;
                }
                break;
            }
            case SkSL::Expression::Kind::kEmpty:
                desc.kind = CgExprKind_Empty;
                break;
            case SkSL::Expression::Kind::kFieldAccess: {
                const auto& f = expr.as<SkSL::FieldAccess>();
                desc.kind = CgExprKind_FieldAccess;
                desc.a = this->lowerExpr(*f.base());
                desc.b = static_cast<uint32_t>(f.fieldIndex());
                desc.owner_kind = static_cast<int8_t>(f.ownerKind());
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const auto& c = expr.as<SkSL::FunctionCall>();
                desc.kind = CgExprKind_FunctionCall;
                desc.aux_type_or_func = this->lowerFuncDecl(&c.function());
                if ((fMode & (kLowerMetal | kLowerWgsl)) &&
                    c.function().intrinsicKind() == SkSL::k_subgroupBroadcast_IntrinsicKind &&
                    c.arguments().size() >= 2) {
                    SKSL_INT id = 0;
                    if (SkSL::ConstantFolder::GetConstantInt(*c.arguments()[1], &id)) {
                        desc.has_const_int = true;
                        desc.int_val = id;
                    }
                }
                lowerArgs(c.arguments());
                callStablePtr = c.stablePointer();
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const auto& idx = expr.as<SkSL::IndexExpression>();
                desc.kind = CgExprKind_Index;
                desc.a = this->lowerExpr(*idx.base());
                desc.b = this->lowerExpr(*idx.index());
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const auto& l = expr.as<SkSL::Literal>();
                desc.double_val = l.value();
                if (l.type().isBoolean()) {
                    desc.kind = CgExprKind_LiteralBool;
                    desc.int_val = l.boolValue() ? 1 : 0;
                } else if (l.type().isInteger()) {
                    desc.kind = CgExprKind_LiteralInt;
                    desc.int_val = l.intValue();
                    if (isSpirv) {
                        desc.has_const_int = true;
                    }
                } else {
                    desc.kind = CgExprKind_LiteralFloat;
                    desc.float_val = l.floatValue();
                }
                if (isSpirv) {
                    isCtc = true;
                    desc.is_compile_time_constant = true;
                    desc.has_constant_value = true;
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const auto& p = expr.as<SkSL::PrefixExpression>();
                desc.kind = CgExprKind_Prefix;
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const auto& p = expr.as<SkSL::PostfixExpression>();
                desc.kind = CgExprKind_Postfix;
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kSetting: {
                std::string_view name = expr.as<SkSL::Setting>().name();
                desc.kind = CgExprKind_Setting;
                desc.text_ptr = sv_ptr(name);
                desc.text_len = name.size();
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const auto& sw = expr.as<SkSL::Swizzle>();
                desc.kind = CgExprKind_Swizzle;
                desc.a = this->lowerExpr(*sw.base());
                const auto& comps = sw.components();
                swizzleLen = std::min<size_t>(static_cast<size_t>(comps.size()), 4);
                for (size_t k = 0; k < swizzleLen; ++k) {
                    swizzleBuf[k] = comps[k];
                }
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const auto& t = expr.as<SkSL::TernaryExpression>();
                desc.kind = CgExprKind_Ternary;
                desc.a = this->lowerExpr(*t.test());
                desc.b = this->lowerExpr(*t.ifTrue());
                desc.c = this->lowerExpr(*t.ifFalse());
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const auto& ref = expr.as<SkSL::VariableReference>();
                desc.kind = CgExprKind_VariableReference;
                desc.aux_type_or_func = this->lowerVar(ref.variable());
                desc.ref_kind = static_cast<int8_t>(ref.refKind());
                desc.b = kInvalidId;
                if (isSpirv &&
                    ref.refKind() == SkSL::VariableRefKind::kRead &&
                    ref.variable()->modifierFlags().isConst() &&
                    ref.variable()->initialValue() != nullptr) {
                    if (const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueOrNull(ref)) {
                        desc.has_constant_value = true;
                        if (cv->isIntLiteral()) {
                            desc.has_const_int = true;
                            desc.int_val = cv->as<SkSL::Literal>().intValue();
                        }
                        if (cv != &expr) {
                            desc.b = this->lowerExpr(*cv);
                        }
                    }
                }
                break;
            }
            default:
                SkDEBUGFAILF("unsupported expression: %s", expr.description().c_str());
                desc.kind = CgExprKind_Empty;
                break;
        }

        const uint32_t* kidsPtr = largeChildren.empty() ? smallChildren : largeChildren.data();
        const size_t kidsLen = largeChildren.empty() ? smallChildCount : largeChildren.size();
        uint32_t id = skia_rs_sksl_cg_add_expr(fRustProg, &desc, kidsPtr, kidsLen,
                                               swizzleBuf, swizzleLen);
        if (isSpirv) {
            if (fExprIsCtc.size() <= id) {
                fExprIsCtc.resize(static_cast<size_t>(id) + 1, 0);
            }
            fExprIsCtc[id] = isCtc ? 1 : 0;
        }
        if (callStablePtr) {
            fCallMap.set(callStablePtr, id);
        }
        return id;
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        CgStmtDesc desc{};
        desc.is_empty = s.isEmpty();
        desc.pos = pack_pos(s.position());
        constexpr size_t kSmallStmtChildren = 16;
        uint32_t smallChildren[kSmallStmtChildren];
        size_t smallChildCount = 0;
        std::vector<uint32_t> largeChildren;
        std::vector<CgSwitchCaseDesc> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const auto& b = s.as<SkSL::Block>();
                desc.kind = CgStmtKind_Block;
                desc.flag = b.isScope();
                const size_t n = static_cast<size_t>(b.children().size());
                if (n <= kSmallStmtChildren) {
                    for (const auto& child : b.children()) {
                        smallChildren[smallChildCount++] = this->lowerStmt(*child);
                    }
                } else {
                    largeChildren.reserve(n);
                    for (const auto& child : b.children()) {
                        largeChildren.push_back(this->lowerStmt(*child));
                    }
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak: desc.kind = CgStmtKind_Break; break;
            case SkSL::Statement::Kind::kContinue: desc.kind = CgStmtKind_Continue; break;
            case SkSL::Statement::Kind::kDiscard: desc.kind = CgStmtKind_Discard; break;
            case SkSL::Statement::Kind::kNop: desc.kind = CgStmtKind_Nop; break;
            case SkSL::Statement::Kind::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                desc.kind = CgStmtKind_Do;
                desc.a = this->lowerStmt(*d.statement());
                desc.b = this->lowerExpr(*d.test());
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const auto& e = s.as<SkSL::ExpressionStatement>();
                desc.kind = CgStmtKind_Expression;
                desc.a = this->lowerExpr(*e.expression());
                desc.flag = ((fMode & (kLowerGlsl | kLowerMetal)) && fProgram.fConfig->fSettings.fOptimize)
                                    ? SkSL::Analysis::HasSideEffects(*e.expression())
                                    : true;
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                desc.kind = CgStmtKind_For;
                desc.a = f.initializer() ? this->lowerStmt(*f.initializer()) : kInvalidId;
                desc.b = f.test() ? this->lowerExpr(*f.test()) : kInvalidId;
                desc.c = f.next() ? this->lowerExpr(*f.next()) : kInvalidId;
                desc.d = this->lowerStmt(*f.statement());
                if (const SkSL::LoopUnrollInfo* ui = f.unrollInfo()) {
                    desc.has_unroll_info = true;
                    desc.unroll_count = ui->fCount;
                }
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const auto& i = s.as<SkSL::IfStatement>();
                desc.kind = CgStmtKind_If;
                desc.a = this->lowerExpr(*i.test());
                desc.b = this->lowerStmt(*i.ifTrue());
                desc.c = i.ifFalse() ? this->lowerStmt(*i.ifFalse()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kReturn: {
                const auto& r = s.as<SkSL::ReturnStatement>();
                desc.kind = CgStmtKind_Return;
                desc.a = r.expression() ? this->lowerExpr(*r.expression()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                desc.kind = CgStmtKind_Switch;
                desc.a = this->lowerExpr(*sw.value());
                cases.reserve(sw.cases().size());
                for (const auto& stmt : sw.cases()) {
                    const auto& c = stmt->as<SkSL::SwitchCase>();
                    cases.push_back(CgSwitchCaseDesc{
                        c.isDefault() ? 0 : c.value(),
                        this->lowerStmt(*c.statement()),
                        c.isDefault(),
                    });
                }
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const auto& vd = s.as<SkSL::VarDeclaration>();
                desc.kind = CgStmtKind_VarDeclaration;
                desc.opaque_decl_ptr = reinterpret_cast<size_t>(&vd);
                desc.a = this->lowerVar(vd.var());
                desc.b = this->lowerType(&vd.baseType());
                desc.array_size = vd.arraySize();
                desc.c = vd.value() ? this->lowerExpr(*vd.value()) : kInvalidId;
                break;
            }
            default:
                SkDEBUGFAILF("unsupported statement: %s", s.description().c_str());
                desc.kind = CgStmtKind_Nop;
                break;
        }
        const uint32_t* kidsPtr = largeChildren.empty() ? smallChildren : largeChildren.data();
        const size_t kidsLen = largeChildren.empty() ? smallChildCount : largeChildren.size();
        return skia_rs_sksl_cg_add_stmt(
                fRustProg, &desc, kidsPtr, kidsLen, cases.data(), cases.size());
    }

    void lowerElement(const SkSL::ProgramElement& e, bool isShared) {
        CgElementDesc desc{};
        desc.pos = pack_pos(e.position());
        switch (e.kind()) {
            case SkSL::ProgramElement::Kind::kExtension: {
                std::string_view name = e.as<SkSL::Extension>().name();
                desc.kind = CgElementKind_Extension;
                desc.name_ptr = sv_ptr(name);
                desc.name_len = name.size();
                break;
            }
            case SkSL::ProgramElement::Kind::kFunction: {
                const auto& fn = e.as<SkSL::FunctionDefinition>();
                desc.kind = CgElementKind_Function;
                desc.a = this->lowerFuncDecl(&fn.declaration());
                desc.b = this->lowerStmt(*fn.body());
                break;
            }
            case SkSL::ProgramElement::Kind::kFunctionPrototype: {
                if (fMode & kLowerSpirv) {
                    desc.kind = CgElementKind_Other;
                } else {
                    desc.kind = CgElementKind_FunctionPrototype;
                    desc.a = this->lowerFuncDecl(&e.as<SkSL::FunctionPrototype>().declaration());
                }
                break;
            }
            case SkSL::ProgramElement::Kind::kGlobalVar: {
                desc.kind = CgElementKind_GlobalVar;
                desc.a = this->lowerStmt(e.as<SkSL::GlobalVarDeclaration>().varDeclaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kInterfaceBlock: {
                const auto& intf = e.as<SkSL::InterfaceBlock>();
                std::string_view typeName = intf.typeName();
                std::string_view instName = intf.instanceName();
                desc.kind = CgElementKind_InterfaceBlock;
                desc.name_ptr = sv_ptr(typeName);
                desc.name_len = typeName.size();
                desc.instance_ptr = sv_ptr(instName);
                desc.instance_len = instName.size();
                desc.a = this->lowerVar(intf.var());
                desc.b = this->lowerType(&intf.var()->type().componentType());
                desc.array_size = intf.arraySize();
                break;
            }
            case SkSL::ProgramElement::Kind::kModifiers: {
                const auto& m = e.as<SkSL::ModifiersDeclaration>();
                desc.kind = CgElementKind_Modifiers;
                desc.layout = pack_layout(m.layout());
                desc.modifier_flags = m.modifierFlags().value();
                break;
            }
            case SkSL::ProgramElement::Kind::kStructDefinition: {
                if (fMode & kLowerSpirv) {
                    desc.kind = CgElementKind_Other;
                } else {
                    desc.kind = CgElementKind_StructDefinition;
                    desc.a = this->lowerType(&e.as<SkSL::StructDefinition>().type());
                }
                break;
            }
            default:
                if (fMode & kLowerSpirv) {
                    desc.kind = CgElementKind_Other;
                } else {
                    SkDEBUGFAILF("unsupported program element: %s\n", e.description().c_str());
                    return;
                }
                break;
        }
        skia_rs_sksl_cg_add_element(fRustProg, &desc, isShared);
    }

    void lowerSpecializations(const SkSL::Analysis::SpecializationInfo& specInfo) {
        specInfo.fSpecializationMap.foreach(
                [&](const SkSL::FunctionDeclaration* declPtr,
                    const SkSL::Analysis::Specializations& specs) {
                    uint32_t funcId = this->lowerFuncDecl(declPtr);
                    skia_rs_sksl_cg_register_spec_func(fRustProg, funcId);
                    for (int specIdx = 0; specIdx < specs.size(); ++specIdx) {
                        std::vector<std::string> descs;
                        std::vector<uint32_t> paramVars, targetVars, exprIds;
                        SkSL::Analysis::GetParameterMappingsForFunction(
                                *declPtr, specInfo, specIdx,
                                [&](int, const SkSL::Variable* param, const SkSL::Expression* expr) {
                                    paramVars.push_back(this->lowerVar(param));
                                    uint32_t targetVar =
                                            expr->is<SkSL::VariableReference>()
                                                    ? this->lowerVar(
                                                              expr->as<SkSL::VariableReference>().variable())
                                                    : kInvalidId;
                                    targetVars.push_back(targetVar);
                                    exprIds.push_back((fMode & kLowerSpirv) ? this->lowerExpr(*expr)
                                                                            : kInvalidId);
                                    descs.push_back(expr->description());
                                });
                        std::vector<CgSpecMappingDesc> mappings;
                        mappings.reserve(paramVars.size());
                        for (size_t i = 0; i < paramVars.size(); ++i) {
                            mappings.push_back(CgSpecMappingDesc{
                                sv_ptr(descs[i]), descs[i].size(), paramVars[i], targetVars[i], exprIds[i],
                            });
                        }
                        skia_rs_sksl_cg_add_spec_entry(fRustProg, funcId, mappings.data(), mappings.size());
                    }
                });

        specInfo.fSpecializedCallMap.foreach(
                [&](const SkSL::Analysis::SpecializedCallKey& callKey,
                    SkSL::Analysis::SpecializationIndex targetSpecIdx) {
                    if (const uint32_t* exprId = fCallMap.find(callKey.fStablePointer)) {
                        skia_rs_sksl_cg_add_call_spec(
                                fRustProg, *exprId, callKey.fParentSpecializationIndex, targetSpecIdx);
                    }
                });
    }

    const SkSL::Program& fProgram;
    const SkSL::Context& fContext;
    const SkSL::BuiltinTypes& fTypes;
    const SkSL::ShaderCaps* fCaps;
    uint32_t fMode;
    void* fRustProg;
    skia_private::THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    skia_private::THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    skia_private::THashMap<const SkSL::FunctionDeclaration*, uint32_t> fFuncMap;
    skia_private::THashMap<const SkSL::FunctionCall*, uint32_t> fCallMap;
    std::vector<uint8_t> fExprIsCtc;
};

}  // namespace

void* LowerProgramForCodegen(const SkSL::Program& program,
                             const SkSL::ShaderCaps* caps,
                             const SkSL::Analysis::SpecializationInfo* specInfo,
                             uint32_t modeFlags) {
    void* rustProg = skia_rs_sksl_cg_program_new();
    UnifiedCodegenLowerer lowerer(program, caps, modeFlags, rustProg);
    lowerer.lowerAll(specInfo);
    return rustProg;
}

}  // namespace skia_rs_sksl
