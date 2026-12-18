/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/gpu/ganesh/gl/win/GrGLMakeNativeInterface_win.cpp
 *   - src/gpu/ganesh/gl/win/GrGLMakeWinInterface.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/win/GrGLMakeWinInterface.h"
#include "src/core/SkLeanWindows.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"

#include <cstdint>
#include <memory>
#include <type_traits>

namespace GrGLInterfaces {

sk_sp<const GrGLInterface> MakeWin() {
    if (nullptr == wglGetCurrentContext()) {
        return nullptr;
    }

    struct FreeModule {
        void operator()(HMODULE m) { (void)FreeLibrary(m); }
    };
    std::unique_ptr<typename std::remove_pointer<HMODULE>::type, FreeModule> module(
            LoadLibraryExA("opengl32.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32));
    if (!module) {
        return nullptr;
    }

    const GrGLGetProc win_get_gl_proc = [](void* ctx, const char* name) -> GrGLFuncPtr {
        SkASSERT(wglGetCurrentContext());
        if (!skia_rs_win_ports_wgl_is_valid_symbol(name)) {
            return nullptr;
        }
        if (GrGLFuncPtr p = reinterpret_cast<GrGLFuncPtr>(
                    GetProcAddress(static_cast<HMODULE>(ctx), name))) {
            return p;
        }
        GrGLFuncPtr p = reinterpret_cast<GrGLFuncPtr>(wglGetProcAddress(name));
        if (skia_rs_win_ports_wgl_is_valid_proc(reinterpret_cast<uintptr_t>(p))) {
            return p;
        }
        return nullptr;
    };

    auto* getString = reinterpret_cast<GrGLGetStringFn*>(
            win_get_gl_proc(static_cast<void*>(module.get()), "glGetString"));
    if (!getString) {
        return nullptr;
    }
    const char* verStr = reinterpret_cast<const char*>(getString(GR_GL_VERSION));
    uint32_t standard = skia_rs_win_ports_wgl_classify_version(verStr);

    if (standard == 2) {
        return GrGLMakeAssembledGLESInterface(static_cast<void*>(module.get()), win_get_gl_proc);
    }
    if (standard == 1) {
        return GrGLMakeAssembledGLInterface(static_cast<void*>(module.get()), win_get_gl_proc);
    }
    return nullptr;
}

}  // namespace GrGLInterfaces

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<const GrGLInterface> GrGLMakeNativeInterface() {
#if defined(_M_ARM64)
    constexpr bool kIsArm64 = true;
#else
    constexpr bool kIsArm64 = false;
#endif
    if (!skia_rs_win_ports_wgl_native_supported(kIsArm64)) {
        return nullptr;
    }
    return GrGLInterfaces::MakeWin();
}
#endif  // SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE

#endif  // defined(SK_BUILD_FOR_WIN)
