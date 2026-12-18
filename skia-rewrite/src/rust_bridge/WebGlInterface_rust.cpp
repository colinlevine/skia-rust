/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-wasm-canvaskit` (`P6B.8`):
//   - src/gpu/ganesh/gl/webgl/GrGLMakeNativeInterface_webgl.cpp

#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLMakeWebGLInterface.h"
#include "include/private/base/SkAssert.h"
#include "src/rust_bridge/gen/skia_rs_wasm_canvaskit.h"

#include <GLES3/gl32.h>

namespace {

GrGLFuncPtr webgl_get_gl_proc(void* /*ctx*/, const char name[]) {
    // Route proc lookup through Rust (`skia-rs-wasm-canvaskit::webgl::resolve_webgl_native_proc`).
    // Emscripten provides all valid WebGL function pointers via headers; we avoid GetProcAddress
    // for code-size reasons and only route `glGetString` dynamically.
    const int32_t procId = skia_rs_wasm_canvaskit_webgl_resolve_proc(name);
    if (procId == 0) {
        return reinterpret_cast<GrGLFuncPtr>(glGetString);
    }
    SkASSERTF(false, "Can't lookup fn %s\n", name);
    return nullptr;
}

}  // namespace

namespace GrGLInterfaces {
sk_sp<const GrGLInterface> MakeWebGL() {
    return GrGLMakeAssembledWebGLInterface(nullptr, webgl_get_gl_proc);
}
}  // namespace GrGLInterfaces

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<const GrGLInterface> GrGLMakeNativeInterface() {
    return GrGLInterfaces::MakeWebGL();
}
#endif
