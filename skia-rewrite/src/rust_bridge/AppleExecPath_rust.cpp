/*
 * Safe Rust thin bridge for `src/utils/SkGetExecutablePath_mac.cpp`
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "src/utils/SkGetExecutablePath.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"

#include <mach-o/dyld.h>
#include <cstdint>
#include <string>

std::string SkGetExecutablePath() {
    uint32_t size = 0;
    _NSGetExecutablePath(nullptr, &size);

    std::string result(size, '\0');
    int status = _NSGetExecutablePath(result.data(), &size);
    size_t finalLen = skia_rs_apple_ports_resolve_dyld_exec_path_len(status, result.size());
    result.resize(finalLen);
    return result;
}
