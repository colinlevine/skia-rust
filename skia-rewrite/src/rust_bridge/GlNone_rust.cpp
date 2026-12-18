/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/gpu/ganesh/gl/GrGLMakeNativeInterface_none.cpp

#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

sk_sp<const GrGLInterface> GrGLMakeNativeInterface() {
    if (skia_rs_fontconfig_opt_gl_none_has_native_interface()) {
        return nullptr;
    }
    return nullptr;
}
