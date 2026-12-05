/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge replacing `src/core/SkSLTypeShared.cpp`.

#include "src/core/SkSLTypeShared.h"
#include "src/rust_bridge/gen/skia_rs_sksl_core.h"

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
