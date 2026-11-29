/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.12 C++/Rust FFI bridge replacing:
//   - `src/core/SkRuntimeEffect.cpp`
//   - `src/core/SkKnownRuntimeEffects.cpp`
//   - `src/core/SkRuntimeBlender.cpp`
// (members of `:core` / `skia_core_sources`).

#include "include/effects/SkRuntimeEffect.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCapabilities.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnce.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/private/SkTArray.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkLRUCache.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRuntimeBlender.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkStreamPriv.h"
#include "src/core/SkWriteBuffer.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/effects/colorfilters/SkRuntimeColorFilter.h"
#include "src/effects/imagefilters/SkMatrixConvolutionImageFilter.h"
#include "src/shaders/SkLocalMatrixShader.h"
#include "src/shaders/SkRuntimeShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"
#include "src/sksl/codegen/SkSLRasterPipelineCodeGenerator.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

class SkColorSpace;
struct SkIPoint;

constexpr bool kRPEnableLiveTrace = false;

#if defined(SK_BUILD_FOR_DEBUGGER)
constexpr bool kLenientSkSLDeserialization = true;
#else
constexpr bool kLenientSkSLDeserialization = false;
#endif

using ChildType = SkRuntimeEffect::ChildType;

// ============================================================================
// Compile-time ABI verification against `skia-rs-runtime-effect/src/types.rs`
// ============================================================================

// SkRuntimeEffect::Uniform::Type
static_assert(sizeof(SkRuntimeEffect::Uniform::Type) == 4);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat) == 0);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat2) == 1);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat3) == 2);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat4) == 3);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat2x2) == 4);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat3x3) == 5);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kFloat4x4) == 6);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kInt) == 7);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kInt2) == 8);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kInt3) == 9);
static_assert(static_cast<int32_t>(SkRuntimeEffect::Uniform::Type::kInt4) == 10);

// SkRuntimeEffect::Uniform::Flags
static_assert(SkRuntimeEffect::Uniform::kArray_Flag == 0x1);
static_assert(SkRuntimeEffect::Uniform::kColor_Flag == 0x2);
static_assert(SkRuntimeEffect::Uniform::kVertex_Flag == 0x4);
static_assert(SkRuntimeEffect::Uniform::kFragment_Flag == 0x8);
static_assert(SkRuntimeEffect::Uniform::kHalfPrecision_Flag == 0x10);

// SkRuntimeEffect::ChildType
static_assert(sizeof(SkRuntimeEffect::ChildType) == 4);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kShader) == 0);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kColorFilter) == 1);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kBlender) == 2);

// SkSL::Version
static_assert(sizeof(SkSL::Version) == 4);
static_assert(static_cast<int32_t>(SkSL::Version::k100) == 0);
static_assert(static_cast<int32_t>(SkSL::Version::k300) == 1);

// SkSL::ProgramKind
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

// SkSL::Type::TypeKind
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

// SkSLType
static_assert(sizeof(SkSLType) == 1);
static_assert(kSkSLTypeCount == 41);
static_assert(static_cast<int8_t>(SkSLType::kVoid) == 0);
static_assert(static_cast<int8_t>(SkSLType::kFloat) == 13);
static_assert(static_cast<int8_t>(SkSLType::kFloat2) == 14);
static_assert(static_cast<int8_t>(SkSLType::kFloat3) == 15);
static_assert(static_cast<int8_t>(SkSLType::kFloat4) == 16);
static_assert(static_cast<int8_t>(SkSLType::kFloat2x2) == 17);
static_assert(static_cast<int8_t>(SkSLType::kFloat3x3) == 18);
static_assert(static_cast<int8_t>(SkSLType::kFloat4x4) == 19);
static_assert(static_cast<int8_t>(SkSLType::kHalf) == 20);
static_assert(static_cast<int8_t>(SkSLType::kHalf2) == 21);
static_assert(static_cast<int8_t>(SkSLType::kHalf3) == 22);
static_assert(static_cast<int8_t>(SkSLType::kHalf4) == 23);
static_assert(static_cast<int8_t>(SkSLType::kHalf2x2) == 24);
static_assert(static_cast<int8_t>(SkSLType::kHalf3x3) == 25);
static_assert(static_cast<int8_t>(SkSLType::kHalf4x4) == 26);
static_assert(static_cast<int8_t>(SkSLType::kInt) == 27);
static_assert(static_cast<int8_t>(SkSLType::kInt2) == 28);
static_assert(static_cast<int8_t>(SkSLType::kInt3) == 29);
static_assert(static_cast<int8_t>(SkSLType::kInt4) == 30);
static_assert(static_cast<int8_t>(SkSLType::kInput) == 40);

// SkFlattenable::Type
static_assert(sizeof(SkFlattenable::Type) == 4);
static_assert(static_cast<int32_t>(SkFlattenable::kSkColorFilter_Type) == 0);
static_assert(static_cast<int32_t>(SkFlattenable::kSkBlender_Type) == 1);
static_assert(static_cast<int32_t>(SkFlattenable::kSkDrawable_Type) == 2);
static_assert(static_cast<int32_t>(SkFlattenable::kSkDrawLooper_Type) == 3);
static_assert(static_cast<int32_t>(SkFlattenable::kSkImageFilter_Type) == 4);
static_assert(static_cast<int32_t>(SkFlattenable::kSkMaskFilter_Type) == 5);
static_assert(static_cast<int32_t>(SkFlattenable::kSkPathEffect_Type) == 6);
static_assert(static_cast<int32_t>(SkFlattenable::kSkShader_Type) == 7);

// SkSL::SampleUsage::Kind
static_assert(sizeof(SkSL::SampleUsage::Kind) == 4);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kPassThrough) == 1);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kUniformMatrix) == 2);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kFragCoord) == 3);
static_assert(static_cast<int32_t>(SkSL::SampleUsage::Kind::kExplicit) == 4);

// SkSL::LayoutFlag & defines & PicturePriv versions
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kColor) == (1 << 3));
static_assert(SkSL::kDefaultInlineThreshold == 50);
static_assert(static_cast<uint32_t>(SkPicturePriv::kSerializeStableKeys) == 108);
static_assert(MatrixConvolutionImageFilter::kMaxUniformKernelSize == 28);
static_assert(MatrixConvolutionImageFilter::kSmallKernelSize == 64);
static_assert(MatrixConvolutionImageFilter::kLargeKernelSize == 256);

// SkKnownRuntimeEffects ranges & all 29 StableKey discriminants
static_assert(sizeof(SkKnownRuntimeEffects::StableKey) == 4);
static_assert(SkKnownRuntimeEffects::kSkiaBuiltInReservedCnt == 500);
static_assert(SkKnownRuntimeEffects::kSkiaKnownRuntimeEffectsReservedCnt == 500);
static_assert(SkKnownRuntimeEffects::kUserDefinedKnownRuntimeEffectsReservedCnt == 100);
static_assert(SkKnownRuntimeEffects::kSkiaKnownRuntimeEffectsStart == 500);
static_assert(SkKnownRuntimeEffects::kSkiaKnownRuntimeEffectsEnd == 1000);
static_assert(SkKnownRuntimeEffects::kUserDefinedKnownRuntimeEffectsStart == 1000);
static_assert(SkKnownRuntimeEffects::kUserDefinedKnownRuntimeEffectsEnd == 1100);
static_assert(SkKnownRuntimeEffects::kUnknownRuntimeEffectIDStart == 1100);
static_assert(SkKnownRuntimeEffects::kStableKeyCnt == 29);

static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kInvalid) == 500);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur4) == 501);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur8) == 502);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur12) == 503);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur16) == 504);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur20) == 505);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlur28) == 506);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur4) == 507);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur8) == 508);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur12) == 509);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur16) == 510);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur20) == 511);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlur28) == 512);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kBlend) == 513);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kDecal) == 514);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kDisplacement) == 515);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLighting) == 516);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLinearMorphology) == 517);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kMagnifier) == 518);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kMatrixConvUniforms) == 519);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kMatrixConvTexSm) == 520);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kMatrixConvTexLg) == 521);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kNormal) == 522);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kSparseMorphology) == 523);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kArithmetic) == 524);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kHighContrast) == 525);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLerp) == 526);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kLuma) == 527);
static_assert(static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::kOverdraw) == 528);

// ============================================================================
// FFI structs & layout assertions
// ============================================================================

struct RuntimeEffectOptionsFfi {
    bool force_unoptimized;
    bool allow_private_access;
    uint32_t stable_key;
    int32_t max_version_allowed;
};
static_assert(sizeof(RuntimeEffectOptionsFfi) == 12);
static_assert(offsetof(RuntimeEffectOptionsFfi, force_unoptimized) == 0);
static_assert(offsetof(RuntimeEffectOptionsFfi, allow_private_access) == 1);
static_assert(offsetof(RuntimeEffectOptionsFfi, stable_key) == 4);
static_assert(offsetof(RuntimeEffectOptionsFfi, max_version_allowed) == 8);

struct RuntimeProgramSettingsFfi {
    int32_t inline_threshold;
    int32_t max_version_allowed;
    bool force_no_inline;
    bool optimize;
    bool use_memory_pool;
};
static_assert(sizeof(RuntimeProgramSettingsFfi) == 12);
static_assert(offsetof(RuntimeProgramSettingsFfi, inline_threshold) == 0);
static_assert(offsetof(RuntimeProgramSettingsFfi, max_version_allowed) == 4);
static_assert(offsetof(RuntimeProgramSettingsFfi, force_no_inline) == 8);
static_assert(offsetof(RuntimeProgramSettingsFfi, optimize) == 9);
static_assert(offsetof(RuntimeProgramSettingsFfi, use_memory_pool) == 10);

struct RuntimeVarUniformInput {
    int32_t array_columns;
    int8_t component_sksl_type;
    bool is_array;
    bool has_precision;
    bool high_precision;
    bool is_color;
};
static_assert(sizeof(RuntimeVarUniformInput) == 12);
static_assert(offsetof(RuntimeVarUniformInput, array_columns) == 0);
static_assert(offsetof(RuntimeVarUniformInput, component_sksl_type) == 4);
static_assert(offsetof(RuntimeVarUniformInput, is_array) == 5);
static_assert(offsetof(RuntimeVarUniformInput, has_precision) == 6);
static_assert(offsetof(RuntimeVarUniformInput, high_precision) == 7);
static_assert(offsetof(RuntimeVarUniformInput, is_color) == 8);

struct RuntimeUniformMeta {
    size_t offset;
    int32_t uniform_type;
    int32_t count;
    uint32_t flags;
    bool ok;
};
static_assert(sizeof(RuntimeUniformMeta) == 24);
static_assert(offsetof(RuntimeUniformMeta, offset) == 0);
static_assert(offsetof(RuntimeUniformMeta, uniform_type) == 8);
static_assert(offsetof(RuntimeUniformMeta, count) == 12);
static_assert(offsetof(RuntimeUniformMeta, flags) == 16);
static_assert(offsetof(RuntimeUniformMeta, ok) == 20);

struct RuntimeEffectAnalysisInput {
    int32_t sample_coords_read;
    int32_t sample_coords_write;
    int8_t kind;
    bool force_unoptimized;
    bool can_draw_on_raster;
    bool has_main;
    bool calls_sample_outside_main;
    bool returns_input_alpha;
    bool calls_color_transform;
    bool returns_opaque_color;
};
static_assert(sizeof(RuntimeEffectAnalysisInput) == 16);
static_assert(offsetof(RuntimeEffectAnalysisInput, sample_coords_read) == 0);
static_assert(offsetof(RuntimeEffectAnalysisInput, sample_coords_write) == 4);
static_assert(offsetof(RuntimeEffectAnalysisInput, kind) == 8);
static_assert(offsetof(RuntimeEffectAnalysisInput, force_unoptimized) == 9);
static_assert(offsetof(RuntimeEffectAnalysisInput, can_draw_on_raster) == 10);
static_assert(offsetof(RuntimeEffectAnalysisInput, has_main) == 11);
static_assert(offsetof(RuntimeEffectAnalysisInput, calls_sample_outside_main) == 12);
static_assert(offsetof(RuntimeEffectAnalysisInput, returns_input_alpha) == 13);
static_assert(offsetof(RuntimeEffectAnalysisInput, calls_color_transform) == 14);
static_assert(offsetof(RuntimeEffectAnalysisInput, returns_opaque_color) == 15);

struct RuntimeEffectFlagsResult {
    uint32_t flags;
    int32_t error_code;
    bool ok;
};
static_assert(sizeof(RuntimeEffectFlagsResult) == 12);
static_assert(offsetof(RuntimeEffectFlagsResult, flags) == 0);
static_assert(offsetof(RuntimeEffectFlagsResult, error_code) == 4);
static_assert(offsetof(RuntimeEffectFlagsResult, ok) == 8);

struct RuntimeStrView {
    const uint8_t* data;
    size_t len;
};
static_assert(sizeof(RuntimeStrView) == 16);
static_assert(offsetof(RuntimeStrView, data) == 0);
static_assert(offsetof(RuntimeStrView, len) == 8);

extern "C" {
uint32_t skia_rs_runtime_compute_effect_hash(const uint8_t* source,
                                             size_t source_len,
                                             const RuntimeEffectOptionsFfi* options);
uint64_t skia_rs_runtime_compute_cache_key(const uint8_t* source, size_t source_len);
size_t skia_rs_runtime_uniform_size_in_bytes(int32_t uniform_type, int32_t count);
RuntimeUniformMeta skia_rs_runtime_layout_var_as_uniform(const RuntimeVarUniformInput* input,
                                                         size_t* offset);
size_t skia_rs_runtime_total_uniform_size(bool has_uniforms, size_t last_offset, size_t last_size);
bool skia_rs_runtime_child_type_from_type_kind(int8_t type_kind, int32_t* out_child_type);
const char* skia_rs_runtime_child_type_to_cstr(int32_t child_type);
bool skia_rs_runtime_flattenable_is_valid_as_child(bool is_null, int32_t flattenable_type);
bool skia_rs_runtime_child_type_from_flattenable(bool is_null,
                                                 int32_t flattenable_type,
                                                 int32_t* out_child_type);
bool skia_rs_runtime_verify_child_effects(const int32_t* expected,
                                          size_t expected_len,
                                          const int32_t* actual,
                                          size_t actual_len);
ptrdiff_t skia_rs_runtime_find_name_index(const RuntimeStrView* names,
                                          size_t names_len,
                                          const uint8_t* target,
                                          size_t target_len);
int8_t skia_rs_runtime_program_kind_for_target(int32_t target, bool allow_private_access);
RuntimeProgramSettingsFfi skia_rs_runtime_make_program_settings(
        const RuntimeEffectOptionsFfi* options);
bool skia_rs_runtime_needs_rp_optimization(uint32_t flags,
                                           bool settings_optimize,
                                           int32_t settings_inline_threshold);
bool skia_rs_runtime_can_draw(int32_t required_version, int32_t caps_version);
RuntimeEffectFlagsResult skia_rs_runtime_compute_effect_flags(
        const RuntimeEffectAnalysisInput* input);
uint32_t skia_rs_runtime_finalize_sample_coords_flag(uint32_t flags,
                                                     int32_t elided_sample_coords,
                                                     int32_t sample_coords_read,
                                                     int32_t sample_coords_write);
const char* skia_rs_runtime_error_message_cstr(int32_t error_code);
RuntimeEffectOptionsFfi skia_rs_runtime_unoptimized_clone_options();
bool skia_rs_runtime_validate_make_instance(uint32_t flags,
                                            int32_t target,
                                            const int32_t* expected,
                                            size_t expected_len,
                                            const int32_t* actual,
                                            size_t actual_len,
                                            size_t uniform_data_size,
                                            size_t expected_uniform_size);
bool skia_rs_runtime_validate_make_deferred_shader(uint32_t flags,
                                                   const int32_t* expected,
                                                   size_t expected_len,
                                                   const int32_t* actual,
                                                   size_t actual_len,
                                                   bool has_callback);
bool skia_rs_runtime_should_copy_uniforms_into_alloc(bool always_copy, bool transformed_changed);

bool skia_rs_runtime_is_skia_known_effect(int32_t candidate);
bool skia_rs_runtime_is_user_defined_effect(int32_t candidate);
bool skia_rs_runtime_is_viable_user_defined_known_effect(int32_t candidate);
bool skia_rs_runtime_maybe_known_effect_key(uint32_t candidate, uint32_t* out_key);
bool skia_rs_runtime_get_known_effect_spec(uint32_t stable_key,
                                           int32_t* out_target,
                                           const char** out_sksl_cstr,
                                           size_t* out_slot_index);

bool skia_rs_runtime_should_serialize_stable_key(uint32_t stable_key);
bool skia_rs_runtime_should_read_stable_key(uint32_t picture_version);
bool skia_rs_runtime_is_valid_missing_known_effect_key(uint32_t candidate_stable_key);
}  // extern "C"

namespace {

constexpr int32_t kTargetShader = 0;
constexpr int32_t kTargetColorFilter = 1;
constexpr int32_t kTargetBlender = 2;

void collect_child_types(const std::vector<SkRuntimeEffect::Child>& reflected,
                         SkSpan<const SkRuntimeEffect::ChildPtr> effectPtrs,
                         STArray<8, int32_t>& expectedTypes,
                         STArray<8, int32_t>& actualTypes) {
    expectedTypes.reserve_exact(SkToInt(reflected.size()));
    for (const auto& c : reflected) {
        expectedTypes.push_back(static_cast<int32_t>(c.type));
    }
    actualTypes.reserve_exact(SkToInt(effectPtrs.size()));
    for (const auto& ptr : effectPtrs) {
        std::optional<ChildType> t = ptr.type();
        actualTypes.push_back(t.has_value() ? static_cast<int32_t>(*t) : -1);
    }
}

bool flattenable_is_valid_as_child(const SkFlattenable* f) {
    return skia_rs_runtime_flattenable_is_valid_as_child(
            f == nullptr, f ? static_cast<int32_t>(f->getFlattenableType()) : -1);
}

}  // namespace

// ============================================================================
// 1. SkRuntimeEffect & SkRuntimeEffectPriv (replaces SkRuntimeEffect.cpp)
// ============================================================================

SkRuntimeEffect::Uniform SkRuntimeEffectPriv::VarAsUniform(const SkSL::Variable& var,
                                                           const SkSL::Context& context,
                                                           size_t* offset) {
    using Uniform = SkRuntimeEffect::Uniform;
    SkASSERT(var.modifierFlags().isUniform());

    const SkSL::Type* type = &var.type();
    bool isArray = type->isArray();
    int32_t arrayColumns = 1;
    if (isArray) {
        arrayColumns = type->columns();
        type = &type->componentType();
    }

    SkSLType skslType = SkSLType::kVoid;
    SkAssertResult(SkSL::type_to_sksltype(context, *type, &skslType));

    RuntimeVarUniformInput input{
            arrayColumns,
            static_cast<int8_t>(skslType),
            isArray,
            type->hasPrecision(),
            type->highPrecision(),
            SkToBool(var.layout().fFlags & SkSL::LayoutFlag::kColor),
    };

    RuntimeUniformMeta meta = skia_rs_runtime_layout_var_as_uniform(&input, offset);
    SkASSERT(meta.ok);
    SkASSERT(SkIsAlign4(*offset));

    Uniform uni;
    uni.name = var.name();
    uni.offset = meta.offset;
    uni.type = static_cast<Uniform::Type>(meta.uniform_type);
    uni.count = meta.count;
    uni.flags = meta.flags;
    return uni;
}

const char* SkRuntimeEffectPriv::ChildTypeToStr(ChildType type) {
    const char* s = skia_rs_runtime_child_type_to_cstr(static_cast<int32_t>(type));
    if (!s) {
        SkUNREACHABLE;
    }
    return s;
}

SkRuntimeEffect::Child SkRuntimeEffectPriv::VarAsChild(const SkSL::Variable& var, int index) {
    int32_t ct = 0;
    if (!skia_rs_runtime_child_type_from_type_kind(static_cast<int8_t>(var.type().typeKind()),
                                                   &ct)) {
        SkUNREACHABLE;
    }
    SkRuntimeEffect::Child c;
    c.name = var.name();
    c.type = static_cast<ChildType>(ct);
    c.index = index;
    return c;
}

sk_sp<const SkData> SkRuntimeEffectPriv::TransformUniforms(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms,
        sk_sp<const SkData> originalData,
        const SkColorSpace* dstCS) {
    if (!dstCS) {
        return originalData;
    }
    SkColorSpaceXformSteps steps(
            sk_srgb_singleton(), kUnpremul_SkAlphaType, dstCS, kUnpremul_SkAlphaType);
    return TransformUniforms(uniforms, std::move(originalData), steps);
}

sk_sp<const SkData> SkRuntimeEffectPriv::TransformUniforms(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms,
        sk_sp<const SkData> originalData,
        const SkColorSpaceXformSteps& steps) {
    using Flags = SkRuntimeEffect::Uniform::Flags;
    using Type = SkRuntimeEffect::Uniform::Type;

    sk_sp<SkData> data = nullptr;
    auto writableData = [&]() {
        if (!data) {
            data = SkData::MakeWithCopy(originalData->data(), originalData->size());
        }
        return data->writable_data();
    };

    for (const auto& u : uniforms) {
        if (u.flags & Flags::kColor_Flag) {
            SkASSERT(u.type == Type::kFloat3 || u.type == Type::kFloat4);
            if (steps.fFlags.mask()) {
                float* color = SkTAddOffset<float>(writableData(), u.offset);
                if (u.type == Type::kFloat4) {
                    for (int i = 0; i < u.count; ++i) {
                        steps.apply(color);
                        color += 4;
                    }
                } else {
                    float rgba[4];
                    for (int i = 0; i < u.count; ++i) {
                        memcpy(rgba, color, 3 * sizeof(float));
                        rgba[3] = 1.0f;
                        steps.apply(rgba);
                        memcpy(color, rgba, 3 * sizeof(float));
                        color += 3;
                    }
                }
            }
        }
    }
    return data ? data : originalData;
}

const SkSL::RP::Program* SkRuntimeEffect::getRPProgram(SkSL::DebugTracePriv* debugTrace) const {
    fCompileRPProgramOnce([&] {
        const SkSL::Program* programToUse = fBaseProgram.get();
        const SkSL::FunctionDefinition* mainToUse = &fMain;

        std::unique_ptr<SkSL::Program> optimizedCopy;
        SkSL::ProgramSettings settings = fBaseProgram->fConfig->fSettings;
        if (skia_rs_runtime_needs_rp_optimization(
                    fFlags, settings.fOptimize, settings.fInlineThreshold)) {
            SkSL::Compiler compiler;
            settings.fOptimize = true;
            settings.fInlineThreshold = SkSL::kDefaultInlineThreshold;
            optimizedCopy = compiler.convertProgram(
                    fBaseProgram->fConfig->fKind, *fBaseProgram->fSource, settings);
            if (optimizedCopy) {
                const auto* mainDecl = optimizedCopy->getFunction("main");
                SkASSERT(mainDecl);
                if (mainDecl) {
                    programToUse = optimizedCopy.get();
                    mainToUse = mainDecl->definition();
                }
            }
        }

        SkSL::DebugTracePriv tempDebugTrace;
        if (debugTrace) {
            const_cast<SkRuntimeEffect*>(this)->fRPProgram = MakeRasterPipelineProgram(
                    *programToUse, *mainToUse, debugTrace, /*writeTraceOps=*/true);
        } else if (kRPEnableLiveTrace) {
            debugTrace = &tempDebugTrace;
            const_cast<SkRuntimeEffect*>(this)->fRPProgram = MakeRasterPipelineProgram(
                    *programToUse, *mainToUse, debugTrace, /*writeTraceOps=*/false);
        } else {
            const_cast<SkRuntimeEffect*>(this)->fRPProgram = MakeRasterPipelineProgram(
                    *programToUse, *mainToUse, /*debugTrace=*/nullptr, /*writeTraceOps=*/false);
        }

        if (kRPEnableLiveTrace) {
            if (fRPProgram) {
                SkDebugf("-----\n\n");
                SkStreamPriv::DebugfStream stream;
                fRPProgram->dump(&stream, /*writeInstructionCount=*/true);
                SkDebugf("\n-----\n\n");
            } else {
                SkDebugf("----- RP unsupported -----\n\n");
            }
        }
    });

    return fRPProgram.get();
}

SkSpan<const float> SkRuntimeEffectPriv::UniformsAsSpan(
        SkSpan<const SkRuntimeEffect::Uniform> uniforms,
        sk_sp<const SkData> originalData,
        bool alwaysCopyIntoAlloc,
        const SkColorSpace* destColorSpace,
        SkArenaAlloc* alloc) {
    sk_sp<const SkData> transformedData =
            SkRuntimeEffectPriv::TransformUniforms(uniforms, originalData, destColorSpace);
    if (skia_rs_runtime_should_copy_uniforms_into_alloc(alwaysCopyIntoAlloc,
                                                        originalData != transformedData)) {
        size_t numBytes = transformedData->size();
        size_t numFloats = numBytes / sizeof(float);
        float* uniformsInAlloc = alloc->makeArrayDefault<float>(numFloats);
        memcpy(uniformsInAlloc, transformedData->data(), numBytes);
        return {uniformsInAlloc, numFloats};
    }
    return SkSpan{static_cast<const float*>(originalData->data()),
                  originalData->size() / sizeof(float)};
}

bool RuntimeEffectRPCallbacks::appendShader(int index) {
    if (SkShader* shader = fChildren[index].shader()) {
        if (fSampleUsages[index].isPassThrough()) {
            return as_SB(shader)->appendStages(fStage, fMatrix);
        }
        SkShaders::MatrixRec nonPassthroughMatrix = fMatrix;
        nonPassthroughMatrix.markTotalMatrixInvalid();
        return as_SB(shader)->appendStages(fStage, nonPassthroughMatrix);
    }
    fStage.fPipeline->appendConstantColor(fStage.fAlloc, SkColors::kTransparent);
    return true;
}

bool RuntimeEffectRPCallbacks::appendColorFilter(int index) {
    if (SkColorFilter* colorFilter = fChildren[index].colorFilter()) {
        return as_CFB(colorFilter)->appendStages(fStage, /*shaderIsOpaque=*/false);
    }
    return true;
}

bool RuntimeEffectRPCallbacks::appendBlender(int index) {
    if (SkBlender* blender = fChildren[index].blender()) {
        return as_BB(blender)->appendStages(fStage);
    }
    fStage.fPipeline->append(SkRasterPipelineOp::srcover);
    return true;
}

void RuntimeEffectRPCallbacks::toLinearSrgb(const void* color) {
    if (fStage.fDstCS) {
        SkColorSpaceXformSteps xform{fStage.fDstCS,
                                     kUnpremul_SkAlphaType,
                                     sk_srgb_linear_singleton(),
                                     kUnpremul_SkAlphaType};
        if (xform.fFlags.mask()) {
            this->applyColorSpaceXform(xform, color);
        }
    }
}

void RuntimeEffectRPCallbacks::fromLinearSrgb(const void* color) {
    if (fStage.fDstCS) {
        SkColorSpaceXformSteps xform{sk_srgb_linear_singleton(),
                                     kUnpremul_SkAlphaType,
                                     fStage.fDstCS,
                                     kUnpremul_SkAlphaType};
        if (xform.fFlags.mask()) {
            this->applyColorSpaceXform(xform, color);
        }
    }
}

void RuntimeEffectRPCallbacks::applyColorSpaceXform(const SkColorSpaceXformSteps& tempXform,
                                                    const void* color) {
    SkColorSpaceXformSteps* xform = fStage.fAlloc->make<SkColorSpaceXformSteps>(tempXform);
    fStage.fPipeline->append(SkRasterPipelineOp::exchange_src, color);
    xform->apply(fStage.fPipeline);
    fStage.fPipeline->append(SkRasterPipelineOp::exchange_src, color);
}

bool SkRuntimeEffectPriv::CanDraw(const SkCapabilities* caps, const SkSL::Program* program) {
    SkASSERT(caps && program);
    SkASSERT(program->fConfig->enforcesSkSLVersion());
    return skia_rs_runtime_can_draw(
            static_cast<int32_t>(program->fConfig->fRequiredSkSLVersion),
            static_cast<int32_t>(caps->skslVersion()));
}

bool SkRuntimeEffectPriv::CanDraw(const SkCapabilities* caps, const SkRuntimeEffect* effect) {
    SkASSERT(effect);
    return CanDraw(caps, effect->fBaseProgram.get());
}

SkRuntimeEffect::ChildPtr::ChildPtr(sk_sp<SkFlattenable> f) : fChild(std::move(f)) {
    SkASSERT(flattenable_is_valid_as_child(fChild.get()));
}

bool SkRuntimeEffectPriv::ReadChildEffects(SkReadBuffer& buffer,
                                           const SkRuntimeEffect* effect,
                                           TArray<SkRuntimeEffect::ChildPtr>* children) {
    size_t childCount = buffer.read32();
    if (effect && !buffer.validate(childCount == effect->children().size())) {
        return false;
    }

    children->clear();
    children->reserve_exact(childCount);

    for (size_t i = 0; i < childCount; i++) {
        sk_sp<SkFlattenable> obj(buffer.readRawFlattenable());
        if (!flattenable_is_valid_as_child(obj.get())) {
            buffer.validate(false);
            return false;
        }
        children->push_back(std::move(obj));
    }

    if (effect) {
        auto childInfo = effect->children();
        SkASSERT(childInfo.size() == SkToSizeT(children->size()));
        STArray<8, int32_t> expectedTypes;
        STArray<8, int32_t> actualTypes;
        expectedTypes.reserve_exact(SkToInt(childCount));
        actualTypes.reserve_exact(SkToInt(childCount));
        for (size_t i = 0; i < childCount; i++) {
            expectedTypes.push_back(static_cast<int32_t>(childInfo[i].type));
            std::optional<ChildType> ct = (*children)[i].type();
            actualTypes.push_back(ct.has_value() ? static_cast<int32_t>(*ct) : -1);
        }
        if (!skia_rs_runtime_verify_child_effects(
                    expectedTypes.data(), expectedTypes.size(),
                    actualTypes.data(), actualTypes.size())) {
            buffer.validate(false);
        }
    }

    return buffer.isValid();
}

void SkRuntimeEffectPriv::WriteChildEffects(SkWriteBuffer& buffer,
                                            SkSpan<const SkRuntimeEffect::ChildPtr> children) {
    buffer.write32(children.size());
    for (const auto& child : children) {
        buffer.writeFlattenable(child.flattenable());
    }
}

SkSL::ProgramSettings SkRuntimeEffect::MakeSettings(const Options& options) {
    RuntimeEffectOptionsFfi opts{
            options.forceUnoptimized,
            options.allowPrivateAccess,
            options.fStableKey,
            static_cast<int32_t>(options.maxVersionAllowed),
    };
    RuntimeProgramSettingsFfi s = skia_rs_runtime_make_program_settings(&opts);
    SkSL::ProgramSettings settings;
    settings.fInlineThreshold = s.inline_threshold;
    settings.fForceNoInline = s.force_no_inline;
    settings.fOptimize = s.optimize;
    settings.fMaxVersionAllowed = static_cast<SkSL::Version>(s.max_version_allowed);
    settings.fUseMemoryPool = s.use_memory_pool;
    return settings;
}

SkRuntimeEffect::Result SkRuntimeEffect::MakeFromSource(SkString sksl,
                                                        const Options& options,
                                                        SkSL::ProgramKind kind) {
    SkSL::Compiler compiler;
    SkSL::ProgramSettings settings = MakeSettings(options);
    std::unique_ptr<SkSL::Program> program =
            compiler.convertProgram(kind, std::string(sksl.c_str(), sksl.size()), settings);

    if (!program) {
        return Result{nullptr, SkStringPrintf("%s", compiler.errorText().c_str())};
    }

    return MakeInternal(std::move(program), options, kind);
}

SkRuntimeEffect::Result SkRuntimeEffect::MakeInternal(std::unique_ptr<SkSL::Program> program,
                                                      const Options& options,
                                                      SkSL::ProgramKind kind) {
    // Compile-time verification of private SkRuntimeEffect::Flags discriminants.
    static_assert(kUsesSampleCoords_Flag == 0x001);
    static_assert(kAllowColorFilter_Flag == 0x002);
    static_assert(kAllowShader_Flag == 0x004);
    static_assert(kAllowBlender_Flag == 0x008);
    static_assert(kSamplesOutsideMain_Flag == 0x010);
    static_assert(kUsesColorTransform_Flag == 0x020);
    static_assert(kAlwaysOpaque_Flag == 0x040);
    static_assert(kAlphaUnchanged_Flag == 0x080);
    static_assert(kDisableOptimization_Flag == 0x100);

    SkSL::Compiler compiler;

    const bool canDrawOnRaster =
            (kind == SkSL::ProgramKind::kPrivateRuntimeColorFilter ||
             kind == SkSL::ProgramKind::kRuntimeColorFilter)
                    ? SkRuntimeEffectPriv::CanDraw(SkCapabilities::RasterBackend().get(),
                                                   program.get())
                    : true;

    const SkSL::FunctionDeclaration* main = program->getFunction("main");
    const SkSL::Variable* coordsParam = main ? main->getMainCoordsParameter() : nullptr;
    const SkSL::ProgramUsage::VariableCounts sampleCoordsUsage =
            coordsParam ? program->usage()->get(*coordsParam)
                        : SkSL::ProgramUsage::VariableCounts{};

    const bool callsSampleOutsideMain =
            main ? SkSL::Analysis::CallsSampleOutsideMain(*program) : false;
    const bool isColorFilter = (kind == SkSL::ProgramKind::kPrivateRuntimeColorFilter ||
                                kind == SkSL::ProgramKind::kRuntimeColorFilter);
    const bool returnsInputAlpha =
            (main && isColorFilter)
                    ? SkSL::Analysis::ReturnsInputAlpha(*main->definition(), *program->usage())
                    : false;
    const bool callsColorTransform =
            main ? SkSL::Analysis::CallsColorTransformIntrinsics(*program) : false;
    const bool returnsOpaqueColor =
            main ? SkSL::Analysis::ReturnsOpaqueColor(*main->definition()) : false;

    RuntimeEffectAnalysisInput analysisInput{
            sampleCoordsUsage.fRead,
            sampleCoordsUsage.fWrite,
            static_cast<int8_t>(kind),
            options.forceUnoptimized,
            canDrawOnRaster,
            main != nullptr,
            callsSampleOutsideMain,
            returnsInputAlpha,
            callsColorTransform,
            returnsOpaqueColor,
    };

    RuntimeEffectFlagsResult flagResult = skia_rs_runtime_compute_effect_flags(&analysisInput);
    if (!flagResult.ok) {
        if (flagResult.error_code == 3) {
            SkUNREACHABLE;
        }
        return Result{nullptr, SkString(skia_rs_runtime_error_message_cstr(flagResult.error_code))};
    }

    uint32_t flags = flagResult.flags;

    if (flags & (kAllowColorFilter_Flag | kAllowBlender_Flag)) {
        SkASSERT(!(flags & kUsesSampleCoords_Flag));
        SkASSERT(!SkSL::Analysis::ReferencesFragCoords(*program));
    }

    size_t offset = 0;
    std::vector<Uniform> uniforms;
    std::vector<Child> children;
    std::vector<SkSL::SampleUsage> sampleUsages;
    int elidedSampleCoords = 0;
    const SkSL::Context& ctx(compiler.context());

    for (const SkSL::ProgramElement* elem : program->elements()) {
        if (elem->is<SkSL::GlobalVarDeclaration>()) {
            const SkSL::GlobalVarDeclaration& global = elem->as<SkSL::GlobalVarDeclaration>();
            const SkSL::VarDeclaration& varDecl = global.declaration()->as<SkSL::VarDeclaration>();
            const SkSL::Variable& var = *varDecl.var();

            if (var.type().isEffectChild()) {
                children.push_back(SkRuntimeEffectPriv::VarAsChild(var, children.size()));
                auto usage = SkSL::Analysis::GetSampleUsage(
                        *program, var, sampleCoordsUsage.fWrite != 0, &elidedSampleCoords);
                sampleUsages.push_back(usage.isSampled() ? usage
                                                         : SkSL::SampleUsage::PassThrough());
            } else if (var.modifierFlags().isUniform()) {
                uniforms.push_back(SkRuntimeEffectPriv::VarAsUniform(var, ctx, &offset));
            }
        }
    }

    flags = skia_rs_runtime_finalize_sample_coords_flag(
            flags, elidedSampleCoords, sampleCoordsUsage.fRead, sampleCoordsUsage.fWrite);

    sk_sp<SkRuntimeEffect> effect(new SkRuntimeEffect(std::move(program),
                                                      options,
                                                      *main->definition(),
                                                      std::move(uniforms),
                                                      std::move(children),
                                                      std::move(sampleUsages),
                                                      flags));
    return Result{std::move(effect), SkString()};
}

sk_sp<SkRuntimeEffect> SkRuntimeEffect::makeUnoptimizedClone() {
    RuntimeEffectOptionsFfi cloneOpts = skia_rs_runtime_unoptimized_clone_options();
    Options options;
    options.forceUnoptimized = cloneOpts.force_unoptimized;
    options.maxVersionAllowed = static_cast<SkSL::Version>(cloneOpts.max_version_allowed);
    options.allowPrivateAccess = cloneOpts.allow_private_access;

    SkSL::ProgramKind kind = fBaseProgram->fConfig->fKind;

    SkSL::Compiler compiler;
    SkSL::ProgramSettings settings = MakeSettings(options);
    std::unique_ptr<SkSL::Program> program =
            compiler.convertProgram(kind, *fBaseProgram->fSource, settings);

    if (!program) {
        return sk_ref_sp(this);
    }

    SkRuntimeEffect::Result result = MakeInternal(std::move(program), options, kind);
    if (!result.effect) {
        SkDEBUGFAILF("makeUnoptimizedClone: MakeInternal failed\n%s",
                     result.errorText.c_str());
        return sk_ref_sp(this);
    }

    return result.effect;
}

SkRuntimeEffect::Result SkRuntimeEffect::MakeForColorFilter(SkString sksl, const Options& options) {
    auto programKind = static_cast<SkSL::ProgramKind>(
            skia_rs_runtime_program_kind_for_target(kTargetColorFilter,
                                                    options.allowPrivateAccess));
    auto result = MakeFromSource(std::move(sksl), options, programKind);
    SkASSERT(!result.effect || result.effect->allowColorFilter());
    return result;
}

SkRuntimeEffect::Result SkRuntimeEffect::MakeForShader(SkString sksl, const Options& options) {
    auto programKind = static_cast<SkSL::ProgramKind>(
            skia_rs_runtime_program_kind_for_target(kTargetShader, options.allowPrivateAccess));
    auto result = MakeFromSource(std::move(sksl), options, programKind);
    SkASSERT(!result.effect || result.effect->allowShader());
    return result;
}

SkRuntimeEffect::Result SkRuntimeEffect::MakeForBlender(SkString sksl, const Options& options) {
    auto programKind = static_cast<SkSL::ProgramKind>(
            skia_rs_runtime_program_kind_for_target(kTargetBlender, options.allowPrivateAccess));
    auto result = MakeFromSource(std::move(sksl), options, programKind);
    SkASSERT(!result.effect || result.effect->allowBlender());
    return result;
}

sk_sp<SkRuntimeEffect> SkMakeCachedRuntimeEffect(
        SkRuntimeEffect::Result (*make)(SkString sksl, const SkRuntimeEffect::Options&),
        SkString sksl) {
    static SkNoDestructor<SkMutex> mutex;
    static SkNoDestructor<SkLRUCache<uint64_t, sk_sp<SkRuntimeEffect>>> cache(11 /*arbitrary*/);

    uint64_t key = skia_rs_runtime_compute_cache_key(
            reinterpret_cast<const uint8_t*>(sksl.c_str()), sksl.size());
    {
        SkAutoMutexExclusive _(*mutex);
        if (sk_sp<SkRuntimeEffect>* found = cache->find(key)) {
            return *found;
        }
    }

    SkRuntimeEffect::Options options;
    SkRuntimeEffectPriv::AllowPrivateAccess(&options);

    auto [effect, err] = make(std::move(sksl), options);
    if (!effect) {
        SkDEBUGFAILF("%s", err.c_str());
        return nullptr;
    }
    SkASSERT(err.isEmpty());

    {
        SkAutoMutexExclusive _(*mutex);
        cache->insert_or_update(key, effect);
    }
    return effect;
}

size_t SkRuntimeEffect::Uniform::sizeInBytes() const {
    static_assert(sizeof(int) == sizeof(float));
    return skia_rs_runtime_uniform_size_in_bytes(static_cast<int32_t>(this->type), this->count);
}

SkRuntimeEffect::SkRuntimeEffect(std::unique_ptr<SkSL::Program> baseProgram,
                                 const Options& options,
                                 const SkSL::FunctionDefinition& main,
                                 std::vector<Uniform>&& uniforms,
                                 std::vector<Child>&& children,
                                 std::vector<SkSL::SampleUsage>&& sampleUsages,
                                 uint32_t flags)
        : fHash(0)
        , fStableKey(options.fStableKey)
        , fName(options.fName)
        , fBaseProgram(std::move(baseProgram))
        , fMain(main)
        , fUniforms(std::move(uniforms))
        , fChildren(std::move(children))
        , fSampleUsages(std::move(sampleUsages))
        , fFlags(flags) {
    SkASSERT(fBaseProgram);
    SkASSERT(fChildren.size() == fSampleUsages.size());

    struct KnownOptions {
        bool forceUnoptimized;
        std::string_view fName;
        bool allowPrivateAccess;
        uint32_t fStableKey;
        SkSL::Version maxVersionAllowed;
    };
    static_assert(sizeof(Options) == sizeof(KnownOptions));

    RuntimeEffectOptionsFfi opts{
            options.forceUnoptimized,
            options.allowPrivateAccess,
            options.fStableKey,
            static_cast<int32_t>(options.maxVersionAllowed),
    };
    fHash = skia_rs_runtime_compute_effect_hash(
            reinterpret_cast<const uint8_t*>(fBaseProgram->fSource->c_str()),
            fBaseProgram->fSource->size(),
            &opts);
}

SkRuntimeEffect::~SkRuntimeEffect() = default;

const std::string& SkRuntimeEffect::source() const {
    return *fBaseProgram->fSource;
}

size_t SkRuntimeEffect::uniformSize() const {
    if (fUniforms.empty()) {
        return skia_rs_runtime_total_uniform_size(false, 0, 0);
    }
    return skia_rs_runtime_total_uniform_size(
            true, fUniforms.back().offset, fUniforms.back().sizeInBytes());
}

const SkRuntimeEffect::Uniform* SkRuntimeEffect::findUniform(std::string_view name) const {
    STArray<16, RuntimeStrView> views;
    views.reserve_exact(SkToInt(fUniforms.size()));
    for (const auto& u : fUniforms) {
        views.push_back(RuntimeStrView{
                reinterpret_cast<const uint8_t*>(u.name.data()), u.name.size()});
    }
    ptrdiff_t idx = skia_rs_runtime_find_name_index(
            views.data(),
            views.size(),
            reinterpret_cast<const uint8_t*>(name.data()),
            name.size());
    return idx < 0 ? nullptr : &fUniforms[static_cast<size_t>(idx)];
}

const SkRuntimeEffect::Child* SkRuntimeEffect::findChild(std::string_view name) const {
    STArray<8, RuntimeStrView> views;
    views.reserve_exact(SkToInt(fChildren.size()));
    for (const auto& c : fChildren) {
        views.push_back(RuntimeStrView{
                reinterpret_cast<const uint8_t*>(c.name.data()), c.name.size()});
    }
    ptrdiff_t idx = skia_rs_runtime_find_name_index(
            views.data(),
            views.size(),
            reinterpret_cast<const uint8_t*>(name.data()),
            name.size());
    return idx < 0 ? nullptr : &fChildren[static_cast<size_t>(idx)];
}

sk_sp<SkShader> SkRuntimeEffectPriv::MakeDeferredShader(
        const SkRuntimeEffect* effect,
        UniformsCallback uniformsCallback,
        SkSpan<const SkRuntimeEffect::ChildPtr> children,
        const SkMatrix* localMatrix) {
    STArray<8, int32_t> expectedTypes;
    STArray<8, int32_t> actualTypes;
    collect_child_types(effect->fChildren, children, expectedTypes, actualTypes);
    if (!skia_rs_runtime_validate_make_deferred_shader(effect->fFlags,
                                                       expectedTypes.data(),
                                                       expectedTypes.size(),
                                                       actualTypes.data(),
                                                       actualTypes.size(),
                                                       static_cast<bool>(uniformsCallback))) {
        return nullptr;
    }
    return SkLocalMatrixShader::MakeWrapped<SkRuntimeShader>(localMatrix,
                                                             sk_ref_sp(effect),
                                                             /*debugTrace=*/nullptr,
                                                             std::move(uniformsCallback),
                                                             children);
}

sk_sp<SkShader> SkRuntimeEffect::makeShader(sk_sp<const SkData> uniforms,
                                            sk_sp<SkShader> childShaders[],
                                            size_t childCount,
                                            const SkMatrix* localMatrix) const {
    SkSpan<const sk_sp<SkShader>> shaders =
            SK_UNSAFE_TODO(SkSpan<const sk_sp<SkShader>>(childShaders, childCount));
    STArray<4, ChildPtr> children(shaders.size());
    for (const sk_sp<SkShader>& shader : shaders) {
        children.emplace_back(shader);
    }
    return this->makeShader(std::move(uniforms), SkSpan(children), localMatrix);
}

sk_sp<SkShader> SkRuntimeEffect::makeShader(sk_sp<const SkData> uniforms,
                                            SkSpan<const ChildPtr> children,
                                            const SkMatrix* localMatrix) const {
    if (!uniforms) {
        uniforms = SkData::MakeEmpty();
    }
    STArray<8, int32_t> expectedTypes;
    STArray<8, int32_t> actualTypes;
    collect_child_types(fChildren, children, expectedTypes, actualTypes);
    if (!skia_rs_runtime_validate_make_instance(fFlags,
                                                kTargetShader,
                                                expectedTypes.data(),
                                                expectedTypes.size(),
                                                actualTypes.data(),
                                                actualTypes.size(),
                                                uniforms->size(),
                                                this->uniformSize())) {
        return nullptr;
    }
    return SkLocalMatrixShader::MakeWrapped<SkRuntimeShader>(localMatrix,
                                                             sk_ref_sp(this),
                                                             /*debugTrace=*/nullptr,
                                                             std::move(uniforms),
                                                             children);
}

sk_sp<SkColorFilter> SkRuntimeEffect::makeColorFilter(
        sk_sp<const SkData> uniforms,
        SkSpan<const sk_sp<SkColorFilter>> childColorFilters) const {
    STArray<4, ChildPtr> children(childColorFilters.size());
    for (const sk_sp<SkColorFilter>& cf : childColorFilters) {
        children.emplace_back(cf);
    }
    return this->makeColorFilter(std::move(uniforms), SkSpan(children));
}

sk_sp<SkColorFilter> SkRuntimeEffect::makeColorFilter(sk_sp<const SkData> uniforms,
                                                      sk_sp<SkColorFilter> childColorFilters[],
                                                      size_t childCount) const {
    return this->makeColorFilter(
            std::move(uniforms),
            SK_UNSAFE_TODO(SkSpan<const sk_sp<SkColorFilter>>(childColorFilters, childCount)));
}

sk_sp<SkColorFilter> SkRuntimeEffect::makeColorFilter(sk_sp<const SkData> uniforms,
                                                      SkSpan<const ChildPtr> children) const {
    if (!uniforms) {
        uniforms = SkData::MakeEmpty();
    }
    STArray<8, int32_t> expectedTypes;
    STArray<8, int32_t> actualTypes;
    collect_child_types(fChildren, children, expectedTypes, actualTypes);
    if (!skia_rs_runtime_validate_make_instance(fFlags,
                                                kTargetColorFilter,
                                                expectedTypes.data(),
                                                expectedTypes.size(),
                                                actualTypes.data(),
                                                actualTypes.size(),
                                                uniforms->size(),
                                                this->uniformSize())) {
        return nullptr;
    }
    return sk_make_sp<SkRuntimeColorFilter>(sk_ref_sp(this), std::move(uniforms), children);
}

sk_sp<SkColorFilter> SkRuntimeEffect::makeColorFilter(sk_sp<const SkData> uniforms) const {
    return this->makeColorFilter(std::move(uniforms), /*children=*/SkSpan<const ChildPtr>{});
}

sk_sp<SkBlender> SkRuntimeEffect::makeBlender(sk_sp<const SkData> uniforms,
                                              SkSpan<const ChildPtr> children) const {
    if (!uniforms) {
        uniforms = SkData::MakeEmpty();
    }
    STArray<8, int32_t> expectedTypes;
    STArray<8, int32_t> actualTypes;
    collect_child_types(fChildren, children, expectedTypes, actualTypes);
    if (!skia_rs_runtime_validate_make_instance(fFlags,
                                                kTargetBlender,
                                                expectedTypes.data(),
                                                expectedTypes.size(),
                                                actualTypes.data(),
                                                actualTypes.size(),
                                                uniforms->size(),
                                                this->uniformSize())) {
        return nullptr;
    }
    return sk_make_sp<SkRuntimeBlender>(sk_ref_sp(this), std::move(uniforms), children);
}

SkRuntimeEffect::TracedShader SkRuntimeEffect::MakeTraced(sk_sp<SkShader> shader,
                                                          const SkIPoint& traceCoord) {
    SkRuntimeEffect* effect = as_SB(shader)->asRuntimeEffect();
    if (!effect) {
        return TracedShader{nullptr, nullptr};
    }
    SkRuntimeShader* rtShader = static_cast<SkRuntimeShader*>(shader.get());
    return rtShader->makeTracedClone(traceCoord);
}

std::optional<ChildType> SkRuntimeEffect::ChildPtr::type() const {
    int32_t ct = 0;
    if (skia_rs_runtime_child_type_from_flattenable(
                fChild == nullptr,
                fChild ? static_cast<int32_t>(fChild->getFlattenableType()) : -1,
                &ct)) {
        return static_cast<ChildType>(ct);
    }
    return std::nullopt;
}

SkShader* SkRuntimeEffect::ChildPtr::shader() const {
    return this->type() == ChildType::kShader ? static_cast<SkShader*>(fChild.get()) : nullptr;
}

SkColorFilter* SkRuntimeEffect::ChildPtr::colorFilter() const {
    return this->type() == ChildType::kColorFilter ? static_cast<SkColorFilter*>(fChild.get())
                                                   : nullptr;
}

SkBlender* SkRuntimeEffect::ChildPtr::blender() const {
    return this->type() == ChildType::kBlender ? static_cast<SkBlender*>(fChild.get()) : nullptr;
}

void SkRuntimeEffect::RegisterFlattenables() {
    SK_REGISTER_FLATTENABLE(SkRuntimeBlender);
    SK_REGISTER_FLATTENABLE(SkRuntimeColorFilter);
    SK_REGISTER_FLATTENABLE(SkRuntimeShader);

    // Previous name
    SkFlattenable::Register("SkRTShader", SkRuntimeShader::CreateProc);
}

sk_sp<SkShader> SkRuntimeEffectBuilder::makeShader(const SkMatrix* localMatrix) const {
    return this->effect()->makeShader(this->uniforms(), this->children(), localMatrix);
}

sk_sp<SkBlender> SkRuntimeEffectBuilder::makeBlender() const {
    return this->effect()->makeBlender(this->uniforms(), this->children());
}

sk_sp<SkColorFilter> SkRuntimeEffectBuilder::makeColorFilter() const {
    return this->effect()->makeColorFilter(this->uniforms(), this->children());
}

// ============================================================================
// 2. SkKnownRuntimeEffects (replaces SkKnownRuntimeEffects.cpp)
// ============================================================================

namespace SkKnownRuntimeEffects {

bool IsSkiaKnownRuntimeEffect(int candidate) {
    return skia_rs_runtime_is_skia_known_effect(candidate);
}

bool IsUserDefinedRuntimeEffect(int candidate) {
    return skia_rs_runtime_is_user_defined_effect(candidate);
}

bool IsViableUserDefinedKnownRuntimeEffect(int candidate) {
    return skia_rs_runtime_is_viable_user_defined_known_effect(candidate);
}

sk_sp<SkRuntimeEffect> MaybeGetKnownRuntimeEffect(uint32_t candidate) {
    uint32_t resolvedKey = 0;
    if (skia_rs_runtime_maybe_known_effect_key(candidate, &resolvedKey)) {
        return sk_ref_sp(GetKnownRuntimeEffect(static_cast<StableKey>(resolvedKey)));
    }
    return nullptr;
}

const SkRuntimeEffect* GetKnownRuntimeEffect(StableKey stableKey) {
    int32_t target = 0;
    const char* sksl = nullptr;
    size_t slotIndex = 0;
    if (!skia_rs_runtime_get_known_effect_spec(
                static_cast<uint32_t>(stableKey), &target, &sksl, &slotIndex)) {
        if (stableKey == StableKey::kInvalid) {
            return nullptr;
        }
        SkUNREACHABLE;
    }

    static SkOnce sOnce[kStableKeyCnt];
    static const SkRuntimeEffect* sEffects[kStableKeyCnt] = {};

    SkASSERT(slotIndex < static_cast<size_t>(kStableKeyCnt));
    sOnce[slotIndex]([&] {
        SkRuntimeEffect::Options options;
        SkRuntimeEffectPriv::SetStableKeyOnOptions(&options, static_cast<uint32_t>(stableKey));
        SkRuntimeEffectPriv::AllowPrivateAccess(&options);

        switch (target) {
            case kTargetShader:
                sEffects[slotIndex] =
                        SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, sksl, options);
                break;
            case kTargetColorFilter:
                sEffects[slotIndex] =
                        SkMakeRuntimeEffect(SkRuntimeEffect::MakeForColorFilter, sksl, options);
                break;
            case kTargetBlender:
                sEffects[slotIndex] =
                        SkMakeRuntimeEffect(SkRuntimeEffect::MakeForBlender, sksl, options);
                break;
            default:
                SkUNREACHABLE;
        }
    });

    return sEffects[slotIndex];
}

}  // namespace SkKnownRuntimeEffects

// ============================================================================
// 3. SkRuntimeBlender (replaces SkRuntimeBlender.cpp)
// ============================================================================

void SkRuntimeBlender::flatten(SkWriteBuffer& buffer) const {
    if (skia_rs_runtime_should_serialize_stable_key(fEffect->fStableKey)) {
        buffer.write32(fEffect->fStableKey);
    } else {
        buffer.write32(0);
        buffer.writeString(fEffect->source().c_str());
    }
    buffer.writeDataAsByteArray(fUniforms.get());
    SkRuntimeEffectPriv::WriteChildEffects(buffer, fChildren);
}

sk_sp<SkFlattenable> SkRuntimeBlender::CreateProc(SkReadBuffer& buffer) {
    if (!buffer.validate(buffer.allowSkSL())) {
        return nullptr;
    }

    sk_sp<SkRuntimeEffect> effect;
    if (skia_rs_runtime_should_read_stable_key(buffer.getVersion())) {
        uint32_t candidateStableKey = buffer.readUInt();
        effect = SkKnownRuntimeEffects::MaybeGetKnownRuntimeEffect(candidateStableKey);
        if (!effect &&
            !buffer.validate(
                    skia_rs_runtime_is_valid_missing_known_effect_key(candidateStableKey))) {
            return nullptr;
        }
    }

    if (!effect) {
        SkString sksl;
        buffer.readString(&sksl);
        effect = SkMakeCachedRuntimeEffect(SkRuntimeEffect::MakeForBlender, std::move(sksl));
    }
    if constexpr (!kLenientSkSLDeserialization) {
        if (!buffer.validate(effect != nullptr)) {
            return nullptr;
        }
    }

    sk_sp<SkData> uniforms = buffer.readByteArrayAsData();

    STArray<4, SkRuntimeEffect::ChildPtr> children;
    if (!SkRuntimeEffectPriv::ReadChildEffects(buffer, effect.get(), &children)) {
        return nullptr;
    }

    if constexpr (kLenientSkSLDeserialization) {
        if (!effect) {
            SkDebugf("Serialized SkSL failed to compile. Ignoring/dropping SkSL blender.\n");
            return nullptr;
        }
    }

    return effect->makeBlender(std::move(uniforms), SkSpan(children));
}

bool SkRuntimeBlender::onAppendStages(const SkStageRec& rec) const {
    if (!SkRuntimeEffectPriv::CanDraw(SkCapabilities::RasterBackend().get(), fEffect.get())) {
        return false;
    }
    if (const SkSL::RP::Program* program = fEffect->getRPProgram(/*debugTrace=*/nullptr)) {
        SkSpan<const float> uniforms = SkRuntimeEffectPriv::UniformsAsSpan(
                fEffect->uniforms(),
                fUniforms,
                /*alwaysCopyIntoAlloc=*/false,
                rec.fDstCS,
                rec.fAlloc);
        SkShaders::MatrixRec matrix(SkMatrix::I());
        matrix.markCTMApplied();
        RuntimeEffectRPCallbacks callbacks(rec, matrix, fChildren, fEffect->fSampleUsages);
        return program->appendStages(rec.fPipeline, rec.fAlloc, &callbacks, uniforms);
    }
    return false;
}
