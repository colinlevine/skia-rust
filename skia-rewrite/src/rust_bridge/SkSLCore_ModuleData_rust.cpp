/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.1 C++/Rust FFI bridge replacing `src/sksl/SkSLModuleDataDefault.cpp`
// (member of `skia_sksl_core_module_sources`).

#include "include/core/SkTypes.h"
#include "src/rust_bridge/gen/skia_rs_sksl_core.h"
#include "src/sksl/SkSLGraphiteModules.h"
#include "src/sksl/SkSLModule.h"

#include <cstdint>
#include <cstring>
#include <string>

#if defined(SK_ENABLE_OPTIMIZE_SIZE) || !defined(SK_DEBUG)
#include "src/sksl/generated/sksl_compute.minified.sksl"
#include "src/sksl/generated/sksl_frag.minified.sksl"
#include "src/sksl/generated/sksl_gpu.minified.sksl"
#include "src/sksl/generated/sksl_public.minified.sksl"
#include "src/sksl/generated/sksl_rt_shader.minified.sksl"
#include "src/sksl/generated/sksl_shared.minified.sksl"
#include "src/sksl/generated/sksl_vert.minified.sksl"
#else
#include "src/sksl/generated/sksl_compute.unoptimized.sksl"
#include "src/sksl/generated/sksl_frag.unoptimized.sksl"
#include "src/sksl/generated/sksl_gpu.unoptimized.sksl"
#include "src/sksl/generated/sksl_public.unoptimized.sksl"
#include "src/sksl/generated/sksl_rt_shader.unoptimized.sksl"
#include "src/sksl/generated/sksl_shared.unoptimized.sksl"
#include "src/sksl/generated/sksl_vert.unoptimized.sksl"
#endif

namespace {

static constexpr const char* kStaticModuleSources[7] = {
        SKSL_MINIFIED_sksl_shared,
        SKSL_MINIFIED_sksl_compute,
        SKSL_MINIFIED_sksl_frag,
        SKSL_MINIFIED_sksl_gpu,
        SKSL_MINIFIED_sksl_public,
        SKSL_MINIFIED_sksl_rt_shader,
        SKSL_MINIFIED_sksl_vert,
};

#ifndef SKIA_RS_U_void_anonymous_copy_string_cb_void_const_uint8_t_2e45ab
#define SKIA_RS_U_void_anonymous_copy_string_cb_void_const_uint8_t_2e45ab
void copy_string_cb(void* ctx, const uint8_t* data, size_t len) {
    auto* out = static_cast<std::string*>(ctx);
    out->assign(reinterpret_cast<const char*>(data), len);
}
#endif

}  // namespace

namespace SkSL {

std::string GetModuleData(ModuleType type, const char* /*filename*/) {
    int32_t idx = skia_rs_sksl_module_static_index(static_cast<int8_t>(type));
    if (idx >= 0 && idx < 7) {
        return std::string(kStaticModuleSources[idx]);
    }
    if (idx == -1) {
        std::string result;
        if (skia_rs_sksl_get_graphite_module_data(
                    static_cast<int8_t>(type), &copy_string_cb, &result)) {
            return result;
        }
        return "";
    }
    SkUNREACHABLE;
}

namespace Loader {

void SetGraphiteModuleData(const GraphiteModules& modules) {
    const char* frag = modules.fFragmentShader ? modules.fFragmentShader : "";
    const char* vert = modules.fVertexShader ? modules.fVertexShader : "";
    int32_t status = skia_rs_sksl_set_graphite_module_data(
            reinterpret_cast<const uint8_t*>(frag),
            std::strlen(frag),
            reinterpret_cast<const uint8_t*>(vert),
            std::strlen(vert));
    SkASSERTF(status != 1, "We should only initialize this once");
    SkASSERT(status == 0);
    (void)status;
}

}  // namespace Loader

}  // namespace SkSL
