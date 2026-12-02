/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing:
//   src/sksl/SkSLGraphiteModules.cpp

#include "src/sksl/SkSLGraphiteModules.h"

#include "include/core/SkTypes.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

#if defined(SK_ENABLE_OPTIMIZE_SIZE) || !defined(SK_DEBUG)
#include "src/sksl/generated/sksl_graphite_frag.minified.sksl"
#include "src/sksl/generated/sksl_graphite_vert.minified.sksl"
#else
#include "src/sksl/generated/sksl_graphite_frag.unoptimized.sksl"
#include "src/sksl/generated/sksl_graphite_vert.unoptimized.sksl"
#endif

extern "C" {
bool skia_rs_graphite_shaders_load_modules(const uint8_t* frag,
                                           size_t frag_len,
                                           const uint8_t* vert,
                                           size_t vert_len);
}  // extern "C"

namespace SkSL::Loader {

void LoadGraphiteModules() {
    const char* frag = SKSL_MINIFIED_sksl_graphite_frag;
    const char* vert = SKSL_MINIFIED_sksl_graphite_vert;
    (void)skia_rs_graphite_shaders_load_modules(
            reinterpret_cast<const uint8_t*>(frag),
            std::strlen(frag),
            reinterpret_cast<const uint8_t*>(vert),
            std::strlen(vert));
}

}  // namespace SkSL::Loader
