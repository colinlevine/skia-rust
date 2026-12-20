/*
 * Safe Rust thin bridge for Phase 6A.3 (`skia-rs-runtime-os`):
 *   - src/core/SkATrace.cpp
 *   - src/core/SkDebug.cpp
 *   - src/core/SkLog.cpp
 *   - src/ports/SkLog_stdio.cpp
 *   - src/ports/SkOSFile_posix.cpp
 *   - src/ports/SkOSFile_stdio.cpp
 *   - src/ports/SkGlobalInitialization_default.cpp
 *   - src/utils/SkOSPath.cpp
 *   - src/utils/SkEventTracer.cpp
 *   - src/utils/SkLogHandler.cpp
 *
 * Note: `src/utils/SkGetExecutablePath_linux.cpp` lives in the separate tiny
 * bridge `src/rust_bridge/RuntimeExecPath_rust.cpp` because GN builds it in
 * standalone executables (`sksl-minify`, `skslc`) separately from `core`.
 */

#include "src/rust_bridge/gen/skia_rs_runtime_os.h"

#include "include/core/SkFlattenable.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"       // IWYU pragma: keep
#include "include/private/SkAttributes.h"   // IWYU pragma: keep
#include "include/private/SkDebug.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkLoadUserConfig.h"
#include "include/private/SkLog.h"
#include "include/private/SkMacros.h"
#include "include/private/SkTemplates.h"
#include "include/utils/SkEventTracer.h"
#include "include/utils/SkLogHandler.h"
#include "include/utils/SkTraceEventPhase.h"
#include "src/core/SkATrace.h"
#include "src/core/SkOSFile.h"
#include "src/utils/SkOSPath.h"

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <new>
#include <vector>

#ifdef SK_BUILD_FOR_ANDROID
    #include <dlfcn.h>
#endif

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    #include <cutils/trace.h>
    #include "src/core/SkTraceEventCommon.h"
#endif

#if !defined(SK_DISABLE_EFFECT_DESERIALIZATION)
    #include "include/core/SkBBHFactory.h"
    #include "include/core/SkColorFilter.h"
    #include "include/core/SkPathEffect.h"
    #include "include/effects/Sk1DPathEffect.h"
    #include "include/effects/Sk2DPathEffect.h"
    #include "include/effects/SkCornerPathEffect.h"
    #include "include/effects/SkDiscretePathEffect.h"
    #include "include/effects/SkImageFilters.h"
    #include "include/effects/SkOverdrawColorFilter.h"
    #include "include/effects/SkPerlinNoiseShader.h"
    #include "include/effects/SkRuntimeEffect.h"
    #include "include/effects/SkShaderMaskFilter.h"
    #include "include/effects/SkTableMaskFilter.h"
    #include "src/core/SkBlendModeBlender.h"
    #include "src/core/SkImageFilter_Base.h"
    #include "src/core/SkLocalMatrixImageFilter.h"
    #include "src/core/SkRecordedDrawable.h"
    #include "src/effects/SkDashImpl.h"
    #include "src/effects/SkEmbossMaskFilter.h"
    #include "src/effects/SkTrimPE.h"
    #include "src/shaders/SkBitmapProcShader.h"
    #include "src/shaders/SkColorFilterShader.h"
    #include "src/shaders/SkImageShader.h"
    #include "src/shaders/SkLocalMatrixShader.h"
    #include "src/shaders/SkPictureShader.h"
    #include "src/shaders/SkShaderBase.h"
    #include "src/shaders/gradients/SkGradientBaseShader.h"
#endif

namespace {

constexpr uint8_t kRuntimeOsATraceActionBegin = 1u << 0;
constexpr uint8_t kRuntimeOsATraceActionEnd   = 1u << 1;

#if !defined(SK_DISABLE_EFFECT_DESERIALIZATION)
constexpr uint8_t kRuntimeOsInitPhaseEffects      = 0;
constexpr uint8_t kRuntimeOsInitPhaseImageFilters = 1;

constexpr uint8_t kRuntimeOsGroupShaders        = 0;
constexpr uint8_t kRuntimeOsGroupColorFilters   = 1;
constexpr uint8_t kRuntimeOsGroupBlenders       = 2;
constexpr uint8_t kRuntimeOsGroupRuntimeEffects = 3;
constexpr uint8_t kRuntimeOsGroupMaskFilters    = 4;
constexpr uint8_t kRuntimeOsGroupPathEffects    = 5;
constexpr uint8_t kRuntimeOsGroupMisc           = 6;
constexpr uint8_t kRuntimeOsGroupImageFilters   = 7;
#endif

#if !defined(SK_BUILD_FOR_WIN)
struct RuntimeOsIterStorage {
    RuntimeOsDirIter* handle;
};
static_assert(sizeof(RuntimeOsIterStorage) <= SkOSFile::Iter::kStorageSize,
              "RuntimeOsIterStorage exceeds SkOSFile::Iter::kStorageSize");
#endif

SkString runtime_os_string_from_bytes(RuntimeOsBytes bytes) {
    SkString result = bytes.len > 0
            ? SkString(reinterpret_cast<const char*>(bytes.ptr), bytes.len)
            : SkString();
    skia_rs_runtime_os_free_bytes(bytes);
    return result;
}

class RuntimeOsDefaultEventTracer : public SkEventTracer {
    SkEventTracer::Handle addTraceEvent(char,
                                        const uint8_t*,
                                        const char*,
                                        uint64_t,
                                        int,
                                        const char**,
                                        const uint8_t*,
                                        const uint64_t*,
                                        uint8_t) override {
        return 0;
    }

    void updateTraceEventDuration(const uint8_t*, const char*, SkEventTracer::Handle) override {}

    const uint8_t* getCategoryGroupEnabled(const char*) override {
        return skia_rs_runtime_os_default_tracer_category_enabled_flag();
    }

    const char* getCategoryGroupName(const uint8_t*) override {
        return skia_rs_runtime_os_default_tracer_category_group_name();
    }

    void newTracingSection(const char*) override {}
};

}  // anonymous namespace

// ============================================================================
// src/utils/SkOSPath.cpp
// ============================================================================

SkString SkOSPath::Join(const char* rootPath, const char* relativePath) {
    RuntimeOsBytes out{nullptr, 0, 0};
    skia_rs_runtime_os_path_join(rootPath, relativePath, static_cast<uint8_t>(SEPARATOR), &out);
    return runtime_os_string_from_bytes(out);
}

SkString SkOSPath::Basename(const char* fullPath) {
    RuntimeOsBytes out{nullptr, 0, 0};
    skia_rs_runtime_os_path_basename(fullPath, static_cast<uint8_t>(SEPARATOR), &out);
    return runtime_os_string_from_bytes(out);
}

SkString SkOSPath::Dirname(const char* fullPath) {
    RuntimeOsBytes out{nullptr, 0, 0};
    skia_rs_runtime_os_path_dirname(fullPath, static_cast<uint8_t>(SEPARATOR), &out);
    return runtime_os_string_from_bytes(out);
}

// ============================================================================
// src/ports/SkOSFile_stdio.cpp & src/ports/SkOSFile_posix.cpp
// ============================================================================

FILE* sk_fopen(const char path[], SkFILE_Flags flags) {
#if defined(SK_DEBUG)
    constexpr bool kLogOnWriteError = true;
#else
    constexpr bool kLogOnWriteError = false;
#endif
    return static_cast<FILE*>(
            skia_rs_runtime_os_fopen(path, static_cast<uint32_t>(flags), kLogOnWriteError));
}

void sk_fclose(FILE* f) {
    skia_rs_runtime_os_fclose(f);
}

size_t sk_fgetsize(FILE* f) {
    SkASSERT(f);
    return skia_rs_runtime_os_fgetsize(f);
}

size_t sk_fwrite(const void* buffer, size_t byteCount, FILE* f) {
    SkASSERT(f);
    return skia_rs_runtime_os_fwrite(buffer, byteCount, f);
}

void sk_fflush(FILE* f) {
    SkASSERT(f);
    skia_rs_runtime_os_fflush(f);
}

size_t sk_ftell(FILE* f) {
    return skia_rs_runtime_os_ftell(f);
}

bool sk_isdir(const char* path) {
    return skia_rs_runtime_os_isdir(path);
}

bool sk_mkdir(const char* path) {
    return skia_rs_runtime_os_mkdir(path);
}

// `SkOSFile_posix.cpp` symbols — on Windows these are implemented by
// `src/rust_bridge/WinOsLog_rust.cpp` (`SkOSFile_win.cpp`).
#if !defined(SK_BUILD_FOR_WIN)
void sk_fsync(FILE* f) {
    skia_rs_runtime_os_fsync(f);
}

int sk_fileno(FILE* f) {
    return skia_rs_runtime_os_fileno(f);
}

bool sk_fidentical(FILE* a, FILE* b) {
    return skia_rs_runtime_os_fidentical(a, b);
}

void* sk_fdmmap(int fd, size_t* size) {
    return skia_rs_runtime_os_fdmmap(fd, size);
}

void* sk_fmmap(FILE* f, size_t* size) {
    return skia_rs_runtime_os_fmmap(f, size);
}

void sk_fmunmap(const void* addr, size_t length) {
    skia_rs_runtime_os_fmunmap(addr, length);
}

size_t sk_qread(FILE* file, void* buffer, size_t count, size_t offset) {
    return skia_rs_runtime_os_qread(file, buffer, count, offset);
}

bool sk_exists(const char* path, SkFILE_Flags flags) {
    return skia_rs_runtime_os_exists(path, static_cast<uint32_t>(flags));
}

SkOSFile::Iter::Iter() {
    new (fSelf) RuntimeOsIterStorage{skia_rs_runtime_os_dir_iter_create()};
}

SkOSFile::Iter::Iter(const char path[], const char suffix[]) {
    new (fSelf) RuntimeOsIterStorage{skia_rs_runtime_os_dir_iter_create()};
    this->reset(path, suffix);
}

SkOSFile::Iter::~Iter() {
    auto* storage = reinterpret_cast<RuntimeOsIterStorage*>(fSelf);
    skia_rs_runtime_os_dir_iter_destroy(storage->handle);
    storage->~RuntimeOsIterStorage();
}

void SkOSFile::Iter::reset(const char path[], const char suffix[]) {
    auto* storage = reinterpret_cast<RuntimeOsIterStorage*>(fSelf);
    skia_rs_runtime_os_dir_iter_reset(storage->handle, path, suffix);
}

bool SkOSFile::Iter::next(SkString* name, bool getDir) {
    auto* storage = reinterpret_cast<RuntimeOsIterStorage*>(fSelf);
    if (name) {
        RuntimeOsBytes out{nullptr, 0, 0};
        if (!skia_rs_runtime_os_dir_iter_next(storage->handle, getDir, &out)) {
            skia_rs_runtime_os_free_bytes(out);
            return false;
        }
        *name = runtime_os_string_from_bytes(out);
        return true;
    }
    return skia_rs_runtime_os_dir_iter_next(storage->handle, getDir, nullptr);
}
#endif  // !defined(SK_BUILD_FOR_WIN)

// ============================================================================
// src/core/SkDebug.cpp, src/core/SkLog.cpp, src/ports/SkLog_stdio.cpp,
// src/utils/SkLogHandler.cpp
// ============================================================================

#if defined(SK_BUILD_FOR_GOOGLE3)
void SkDebugfForDumpStackTrace(const char* data, void* unused) {
    SkDebugf("%s", data);
}
#endif

#if !defined(SkDebugf)
void SkDebugf(const char format[], ...) {
    va_list args;
    va_start(args, format);
    SkLogVAList(SkLogPriority::kDebug, format, args);
    va_end(args);
}
#endif

#if !defined(SkLog)
void SkLog(SkLogPriority priority, const char format[], ...) {
    va_list args;
    va_start(args, format);

    if (auto handler = SkLogHandler::GetInstance()) {
        va_list argsCopy;
        va_copy(argsCopy, args);
        handler->onLog(priority, format, argsCopy);
        va_end(argsCopy);
    }

    SkLogVAList(priority, format, args);
    va_end(args);
}
#endif

#if !defined(SK_BUILD_FOR_WIN) && !defined(SK_BUILD_FOR_ANDROID)
void SkLogVAList(SkLogPriority priority, const char format[], va_list args) {
    if (!format) {
        return;
    }
    char stackBuf[1024];
    va_list argsCopy;
    va_copy(argsCopy, args);
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
    int needed = std::vsnprintf(stackBuf, sizeof(stackBuf), format, argsCopy);
#pragma GCC diagnostic pop
    va_end(argsCopy);
    if (needed < 0) {
        return;
    }
    size_t len = static_cast<size_t>(needed);
    if (len < sizeof(stackBuf)) {
        skia_rs_runtime_os_log_write(static_cast<int32_t>(priority), stackBuf, len);
        return;
    }
    std::vector<char> heapBuf(len + 1);
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
    int written = std::vsnprintf(heapBuf.data(), heapBuf.size(), format, args);
#pragma GCC diagnostic pop
    if (written > 0) {
        skia_rs_runtime_os_log_write(
                static_cast<int32_t>(priority), heapBuf.data(), static_cast<size_t>(written));
    }
}
#endif  // !defined(SK_BUILD_FOR_WIN) && !defined(SK_BUILD_FOR_ANDROID)

bool SkLogHandler::SetInstance(sk_sp<SkLogHandler> handler) {
    SkLogHandler* h = handler.release();
    if (!skia_rs_runtime_os_log_handler_set_instance(h)) {
        SkSafeUnref(h);
        return false;
    }
    SK_INTENTIONALLY_LEAKED(h);
    return true;
}

sk_sp<SkLogHandler> SkLogHandler::GetInstance() {
    return sk_ref_sp(static_cast<SkLogHandler*>(skia_rs_runtime_os_log_handler_get_instance()));
}

// ============================================================================
// src/utils/SkEventTracer.cpp & src/core/SkATrace.cpp
// ============================================================================

bool SkEventTracer::SetInstance(SkEventTracer* tracer) {
    if (!skia_rs_runtime_os_event_tracer_set_instance(tracer)) {
        delete tracer;
        return false;
    }
    SK_INTENTIONALLY_LEAKED(tracer);
    std::atexit([]() { GetInstance()->onExit(); });
    return true;
}

SkEventTracer* SkEventTracer::GetInstance() {
    if (void* tracer = skia_rs_runtime_os_event_tracer_get_instance()) {
        return static_cast<SkEventTracer*>(tracer);
    }
    static RuntimeOsDefaultEventTracer* defaultTracer = new RuntimeOsDefaultEventTracer;
    return defaultTracer;
}

SkATrace::SkATrace() : fBeginSection(nullptr), fEndSection(nullptr), fIsEnabled(nullptr) {
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
    fIsEnabled = [] { return static_cast<bool>(CC_UNLIKELY(ATRACE_ENABLED())); };
    fBeginSection = [](const char* name) { ATRACE_BEGIN(name); };
    fEndSection = [] { ATRACE_END(); };
#elif defined(SK_BUILD_FOR_ANDROID)
    if (void* lib = dlopen("libandroid.so", RTLD_NOW | RTLD_LOCAL)) {
        fBeginSection = (decltype(fBeginSection))dlsym(lib, "ATrace_beginSection");
        fEndSection = (decltype(fEndSection))dlsym(lib, "ATrace_endSection");
        fIsEnabled = (decltype(fIsEnabled))dlsym(lib, "ATrace_isEnabled");
    }
#endif

    if (!fIsEnabled) {
        fIsEnabled = [] { return false; };
    }
}

SkEventTracer::Handle SkATrace::addTraceEvent(char phase,
                                              const uint8_t*,
                                              const char* name,
                                              uint64_t,
                                              int,
                                              const char**,
                                              const uint8_t*,
                                              const uint64_t*,
                                              uint8_t) {
    uint8_t actions = skia_rs_runtime_os_atrace_add_event_actions(
            fIsEnabled ? fIsEnabled() : false, static_cast<uint8_t>(phase));
    if ((actions & kRuntimeOsATraceActionBegin) && fBeginSection) {
        fBeginSection(name);
    }
    if ((actions & kRuntimeOsATraceActionEnd) && fEndSection) {
        fEndSection();
    }
    return 0;
}

void SkATrace::updateTraceEventDuration(const uint8_t*, const char*, SkEventTracer::Handle) {
    if (skia_rs_runtime_os_atrace_should_end_section(fIsEnabled ? fIsEnabled() : false) &&
        fEndSection) {
        fEndSection();
    }
}

const uint8_t* SkATrace::getCategoryGroupEnabled(const char*) {
    return skia_rs_runtime_os_atrace_category_enabled_flag();
}

// ============================================================================
// src/ports/SkGlobalInitialization_default.cpp
// ============================================================================

#if defined(SK_DISABLE_EFFECT_DESERIALIZATION)

void SkFlattenable::PrivateInitializer::InitEffects() {}
void SkFlattenable::PrivateInitializer::InitImageFilters() {}

#else

void SkFlattenable::PrivateInitializer::InitEffects() {
    if (!skia_rs_runtime_os_global_init_begin(kRuntimeOsInitPhaseEffects)) {
        return;
    }

    // Shaders.
    SkRegisterBlendShaderFlattenable();
    SK_REGISTER_FLATTENABLE(SkColorFilterShader);
    SkRegisterColorShaderFlattenable();
    SkRegisterCoordClampShaderFlattenable();
    SkRegisterEmptyShaderFlattenable();
    SK_REGISTER_FLATTENABLE(SkLocalMatrixShader);
    SK_REGISTER_FLATTENABLE(SkPictureShader);
    SkRegisterConicalGradientShaderFlattenable();
    SkRegisterLinearGradientShaderFlattenable();
    SkRegisterRadialGradientShaderFlattenable();
    SkRegisterSweepGradientShaderFlattenable();
    SkRegisterPerlinNoiseShaderFlattenable();
    SkRegisterWorkingColorSpaceShaderFlattenable();
    SkShaderBase::RegisterFlattenables();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupShaders);

    // Color filters.
    SkRegisterMatrixColorFilterFlattenable();
    SkRegisterComposeColorFilterFlattenable();
    SkRegisterModeColorFilterFlattenable();
    SkRegisterSkColorSpaceXformColorFilterFlattenable();
    SkRegisterWorkingFormatColorFilterFlattenable();
    SkRegisterTableColorFilterFlattenable();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupColorFilters);

    // Blenders.
    SK_REGISTER_FLATTENABLE(SkBlendModeBlender);
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupBlenders);

    // Runtime shaders, color filters, and blenders.
    SkRuntimeEffect::RegisterFlattenables();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupRuntimeEffects);

    // Mask filters.
    SK_REGISTER_FLATTENABLE(SkEmbossMaskFilter);
    SkMaskFilter::RegisterFlattenables();
    SkShaderMaskFilter::RegisterFlattenables();
    SkTableMaskFilter::RegisterFlattenables();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupMaskFilters);

    // Path effects.
    SkCornerPathEffect::RegisterFlattenables();
    SK_REGISTER_FLATTENABLE(SkDashImpl);
    SkDiscretePathEffect::RegisterFlattenables();
    SkLine2DPathEffect::RegisterFlattenables();
    SkPath2DPathEffect::RegisterFlattenables();
    SkPath1DPathEffect::RegisterFlattenables();
    SK_REGISTER_FLATTENABLE(SkTrimPE);
    SkPathEffectBase::RegisterFlattenables();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupPathEffects);

    // Misc.
    SK_REGISTER_FLATTENABLE(SkRecordedDrawable);
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupMisc);

    skia_rs_runtime_os_global_init_finish(kRuntimeOsInitPhaseEffects);
}

void SkFlattenable::PrivateInitializer::InitImageFilters() {
    if (!skia_rs_runtime_os_global_init_begin(kRuntimeOsInitPhaseImageFilters)) {
        return;
    }

    SkRegisterBlendImageFilterFlattenable();
    SkRegisterBlurImageFilterFlattenable();
    SkRegisterColorFilterImageFilterFlattenable();
    SkRegisterComposeImageFilterFlattenable();
    SkRegisterCropImageFilterFlattenable();
    SkRegisterDisplacementMapImageFilterFlattenable();
    SkRegisterImageImageFilterFlattenable();
    SkRegisterLightingImageFilterFlattenables();
    SkRegisterMagnifierImageFilterFlattenable();
    SkRegisterMatrixConvolutionImageFilterFlattenable();
    SkRegisterMatrixTransformImageFilterFlattenable();
    SkRegisterMergeImageFilterFlattenable();
    SkRegisterMorphologyImageFilterFlattenables();
    SkRegisterPictureImageFilterFlattenable();
    SkRegisterRuntimeImageFilterFlattenable();
    SkRegisterShaderImageFilterFlattenable();
    SK_REGISTER_FLATTENABLE(SkLocalMatrixImageFilter);
    SkRegisterLegacyDropShadowImageFilterFlattenable();
    skia_rs_runtime_os_global_init_record_group(kRuntimeOsGroupImageFilters);

    skia_rs_runtime_os_global_init_finish(kRuntimeOsInitPhaseImageFilters);
}

#endif
