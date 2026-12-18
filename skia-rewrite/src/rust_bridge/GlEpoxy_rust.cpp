/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/gpu/ganesh/gl/epoxy/GrGLMakeEpoxyEGLInterface.cpp

#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/epoxy/GrGLMakeEpoxyEGLInterface.h"
#include "include/private/SkAssert.h"
#include "src/gpu/ganesh/gl/GrGLCoreFunctions.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include <cstdint>
#include <epoxy/egl.h>
#include <epoxy/gl.h>

namespace {

GrGLFuncPtr epoxy_get_gl_proc(void* ctx, const char name[]) {
    SkASSERT(nullptr == ctx);
    int32_t idx = skia_rs_fontconfig_opt_epoxy_core_function_index(name);
    if (idx >= 0) {
        int32_t cur = 0;
#define M(X) if (idx == cur++) { return reinterpret_cast<GrGLFuncPtr>(epoxy_##X); }
        GR_GL_CORE_FUNCTIONS_EACH(M)
#undef M
    }
    return epoxy_eglGetProcAddress(name);
}

}  // namespace

namespace GrGLInterfaces {
sk_sp<const GrGLInterface> MakeEpoxyEGL() {
    return GrGLMakeAssembledInterface(nullptr, epoxy_get_gl_proc);
}
}  // namespace GrGLInterfaces
