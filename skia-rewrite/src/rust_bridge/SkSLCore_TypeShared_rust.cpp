/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.1 C++/Rust FFI bridge replacing `src/core/SkSLTypeShared.cpp`
// (member of `skia_core_sources`).

#include "src/core/SkSLTypeShared.h"

#include <cstdint>

// Compile-time verification of all 41 SkSLType discriminants against `type_shared.rs`.
static_assert(sizeof(SkSLType) == 1);
static_assert(kSkSLTypeCount == 41);
static_assert(static_cast<int8_t>(SkSLType::kVoid) == 0);
static_assert(static_cast<int8_t>(SkSLType::kBool) == 1);
static_assert(static_cast<int8_t>(SkSLType::kBool2) == 2);
static_assert(static_cast<int8_t>(SkSLType::kBool3) == 3);
static_assert(static_cast<int8_t>(SkSLType::kBool4) == 4);
static_assert(static_cast<int8_t>(SkSLType::kShort) == 5);
static_assert(static_cast<int8_t>(SkSLType::kShort2) == 6);
static_assert(static_cast<int8_t>(SkSLType::kShort3) == 7);
static_assert(static_cast<int8_t>(SkSLType::kShort4) == 8);
static_assert(static_cast<int8_t>(SkSLType::kUShort) == 9);
static_assert(static_cast<int8_t>(SkSLType::kUShort2) == 10);
static_assert(static_cast<int8_t>(SkSLType::kUShort3) == 11);
static_assert(static_cast<int8_t>(SkSLType::kUShort4) == 12);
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
static_assert(static_cast<int8_t>(SkSLType::kUInt) == 31);
static_assert(static_cast<int8_t>(SkSLType::kUInt2) == 32);
static_assert(static_cast<int8_t>(SkSLType::kUInt3) == 33);
static_assert(static_cast<int8_t>(SkSLType::kUInt4) == 34);
static_assert(static_cast<int8_t>(SkSLType::kTexture2DSampler) == 35);
static_assert(static_cast<int8_t>(SkSLType::kTextureExternalSampler) == 36);
static_assert(static_cast<int8_t>(SkSLType::kTexture2DRectSampler) == 37);
static_assert(static_cast<int8_t>(SkSLType::kTexture2D) == 38);
static_assert(static_cast<int8_t>(SkSLType::kSampler) == 39);
static_assert(static_cast<int8_t>(SkSLType::kInput) == 40);

extern "C" {
const char* skia_rs_sksl_type_string(int8_t t);
bool skia_rs_sksl_type_is_full_precision_numeric(int8_t t);
int32_t skia_rs_sksl_type_matrix_size(int8_t t);
bool skia_rs_sksl_type_is_combined_sampler(int8_t t);
}  // extern "C"

const char* SkSLTypeString(SkSLType t) {
    const char* s = skia_rs_sksl_type_string(static_cast<int8_t>(t));
    if (!s) {
        SkUNREACHABLE;
    }
    return s;
}

bool SkSLTypeIsFullPrecisionNumericType(SkSLType type) {
    return skia_rs_sksl_type_is_full_precision_numeric(static_cast<int8_t>(type));
}

int SkSLTypeMatrixSize(SkSLType type) {
    return skia_rs_sksl_type_matrix_size(static_cast<int8_t>(type));
}

bool SkSLTypeIsCombinedSamplerType(SkSLType type) {
    return skia_rs_sksl_type_is_combined_sampler(static_cast<int8_t>(type));
}
