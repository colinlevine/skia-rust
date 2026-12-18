/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/gpu/ganesh/gl/glx/GrGLMakeGLXInterface.cpp
//   - src/gpu/ganesh/gl/glx/GrGLMakeNativeInterface_glx.cpp

#include "include/core/SkRefCnt.h"
#include "include/core/SkTypes.h"
#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/glx/GrGLMakeGLXInterface.h"
#include "include/private/SkAssert.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

// Define this to get a prototype for glXGetProcAddress on some systems.
#define GLX_GLXEXT_PROTOTYPES 1
#include <GL/gl.h>
#include <GL/glx.h>

namespace {

GrGLFuncPtr glx_get(void* ctx, const char name[]) {
    if (!skia_rs_fontconfig_opt_glx_should_query_proc(name)) {
        return nullptr;
    }

    SkASSERT(nullptr == ctx);
    SkASSERT(glXGetCurrentContext());
    return glXGetProcAddress(reinterpret_cast<const GLubyte*>(name));
}

}  // namespace

namespace GrGLInterfaces {
sk_sp<const GrGLInterface> MakeGLX() {
    if (!skia_rs_fontconfig_opt_glx_can_assemble(nullptr != glXGetCurrentContext())) {
        return nullptr;
    }

    return GrGLMakeAssembledInterface(nullptr, glx_get);
}
}  // namespace GrGLInterfaces

#if !defined(SK_DISABLE_LEGACY_GLXINTERFACE_FACTORY)
sk_sp<const GrGLInterface> GrGLMakeGLXInterface() { return GrGLInterfaces::MakeGLX(); }
#endif

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<const GrGLInterface> GrGLMakeNativeInterface() { return GrGLInterfaces::MakeGLX(); }
#endif
