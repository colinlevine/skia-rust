/*
 * Thin C++ bridge delegating runtime ICU symbol version probing & pinning to
 * safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - modules/skunicode/src/SkUnicode_icu_runtime.cpp
 */

#include "include/core/SkTypes.h"
#include "modules/skunicode/src/SkUnicode_icupriv.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include <dlfcn.h>

#define SK_RUNTIME_ICU_PATHS "libicuuc.so"

namespace {

void* dlsym_probe(void* ctx, const char* symbol) {
    return dlsym(ctx, symbol);
}

}  // namespace

std::unique_ptr<SkICULib> SkLoadICULib() {
    static constexpr char const* gLibPaths[] = {SK_RUNTIME_ICU_PATHS};

    void* dlhnd = nullptr;
    for (const auto path : gLibPaths) {
        dlhnd = dlopen(path, RTLD_LAZY);
        if (dlhnd) {
            break;
        }
    }
    if (!dlhnd) {
        SkDEBUGF("ICU loader: failed to open libicuuc.\n");
        return nullptr;
    }

    OptBackendsIcuRuntimeResolver* resolver = skia_rs_opt_unicode_icu_runtime_create();
    auto resolve_sym = [&](const char name[], bool required = false) -> void* {
        return skia_rs_opt_unicode_icu_runtime_resolve(
                resolver, name, required, dlhnd, &dlsym_probe);
    };

    SkICULib lib{};

    #define SKICU_FUNC(fname) *(void**)(&lib.f_##fname) = resolve_sym(#fname, true);
    SKICU_EMIT_FUNCS
    #undef SKICU_FUNC

    *(void**)(&lib.f_ubrk_clone_) = resolve_sym("ubrk_clone");
    *(void**)(&lib.f_ubrk_safeClone_) = resolve_sym("ubrk_safeClone");
    *(void**)(&lib.f_ubrk_getLocaleByType) = resolve_sym("ubrk_getLocaleByType");

    bool ok = skia_rs_opt_unicode_icu_runtime_is_complete(
            resolver, lib.f_ubrk_clone_ != nullptr, lib.f_ubrk_safeClone_ != nullptr);
    skia_rs_opt_unicode_icu_runtime_destroy(resolver);

    if (!ok) {
        SkDEBUGF("ICU loader: failed to resolve required symbols.");
        dlclose(dlhnd);
        return nullptr;
    }

    return std::make_unique<SkICULib>(lib);
}
