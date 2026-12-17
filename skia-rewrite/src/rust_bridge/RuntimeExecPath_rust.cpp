/*
 * Safe Rust thin bridge for `src/utils/SkGetExecutablePath_linux.cpp`
 * (Phase 6A.3 `skia-rs-runtime-os`).
 *
 * Kept separate from `RuntimeOs_rust.cpp` because `SkGetExecutablePath_linux.cpp`
 * is compiled into standalone targets (`sksl-minify`, `skslc`) separately from
 * `core`, preventing duplicate symbol errors when linking tools/dm.
 */

#include "src/utils/SkGetExecutablePath.h"
#include "src/rust_bridge/gen/skia_rs_runtime_os.h"

#include <string>

namespace {

std::string runtime_exec_path_string_from_bytes(RuntimeOsBytes bytes) {
    std::string result = bytes.len > 0
            ? std::string(reinterpret_cast<const char*>(bytes.ptr), bytes.len)
            : std::string();
    skia_rs_runtime_os_free_bytes(bytes);
    return result;
}

}  // anonymous namespace

std::string SkGetExecutablePath() {
    RuntimeOsBytes out{nullptr, 0, 0};
    skia_rs_runtime_os_get_executable_path(&out);
    return runtime_exec_path_string_from_bytes(out);
}
