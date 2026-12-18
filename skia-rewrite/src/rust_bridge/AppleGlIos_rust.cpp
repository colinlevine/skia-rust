/*
 * Safe Rust thin bridge for `src/gpu/ganesh/gl/iOS/GrGLMakeNativeInterface_iOS.cpp`
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "include/core/SkTypes.h"
#ifdef SK_BUILD_FOR_IOS

#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/ios/GrGLMakeIOSInterface.h"
#include "include/private/SkTemplates.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"

#include <dlfcn.h>
#include <memory>

namespace GrGLInterfaces {
sk_sp<const GrGLInterface> MakeIOS() {
    const char* path = skia_rs_apple_ports_opengl_dylib_path();
    std::unique_ptr<void, SkFunctionObject<dlclose>> lib(dlopen(path, RTLD_LAZY));
    return GrGLMakeAssembledGLESInterface(lib.get(), [](void* ctx, const char* name) -> GrGLFuncPtr {
        if (!skia_rs_apple_ports_is_valid_gl_symbol(name)) {
            return nullptr;
        }
        return reinterpret_cast<GrGLFuncPtr>(dlsym(ctx ? ctx : RTLD_DEFAULT, name));
    });
}
}  // namespace GrGLInterfaces

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<const GrGLInterface> GrGLMakeNativeInterface() {
    return GrGLInterfaces::MakeIOS();
}
#endif

#endif  // SK_BUILD_FOR_IOS
