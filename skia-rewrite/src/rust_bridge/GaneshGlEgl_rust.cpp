/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`):
//   - src/gpu/ganesh/gl/egl/GrGLMakeEGLInterface.cpp
//   - src/gpu/ganesh/gl/egl/GrGLMakeNativeInterface_egl.cpp

#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/egl/GrGLMakeEGLInterface.h"
#include "include/private/SkAssert.h"
#include "src/gpu/ganesh/gl/GrGLCoreFunctions.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"

#include <EGL/egl.h>
#ifndef GL_GLEXT_PROTOTYPES
#define GL_GLEXT_PROTOTYPES
#endif
#include <GLES2/gl2.h>

#include <cstdint>
#include <iterator>

namespace {

extern "C" {
int32_t skia_rs_ganesh_gl_core_egl_core_function_index(const char* name);
}  // extern "C"

GrGLFuncPtr egl_get_gl_proc(void* ctx, const char name[]) {
    SkASSERT(nullptr == ctx);
    static const GrGLFuncPtr kCoreTable[] = {
#define M(X) reinterpret_cast<GrGLFuncPtr>(X),
        GR_GL_CORE_FUNCTIONS_EACH(M)
#undef M
    };
    int32_t idx = skia_rs_ganesh_gl_core_egl_core_function_index(name);
    if (idx >= 0 && static_cast<size_t>(idx) < std::size(kCoreTable)) {
        return kCoreTable[idx];
    }
    return eglGetProcAddress(name);
}

}  // namespace

namespace GrGLInterfaces {
sk_sp<const GrGLInterface> MakeEGL() {
    return GrGLMakeAssembledInterface(nullptr, egl_get_gl_proc);
}
}  // namespace GrGLInterfaces

#if !defined(SK_DISABLE_LEGACY_EGLINTERFACE_FACTORY)
sk_sp<const GrGLInterface> GrGLMakeEGLInterface() { return GrGLInterfaces::MakeEGL(); }
#endif

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<const GrGLInterface> GrGLMakeNativeInterface() { return GrGLMakeEGLInterface(); }
#endif
