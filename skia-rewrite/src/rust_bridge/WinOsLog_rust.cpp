/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/ports/SkOSFile_win.cpp
 *   - src/ports/SkLog_win.cpp
 *   - src/utils/SkGetExecutablePath_win.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "include/private/SkDebug.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkLog.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "src/core/SkLeanWindows.h"
#include "src/core/SkOSFile.h"
#include "src/core/SkStringUtils.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"
#include "src/utils/SkGetExecutablePath.h"

#include <cstdarg>
#include <cstring>
#include <io.h>
#include <new>
#include <stdio.h>
#include <string>
#include <sys/stat.h>

// ============================================================================
// SkOSFile_win.cpp
// ============================================================================

void sk_fsync(FILE* f) {
    _commit(sk_fileno(f));
}

bool sk_exists(const char* path, SkFILE_Flags flags) {
    int mode = skia_rs_win_ports_file_access_mode(static_cast<uint32_t>(flags));
    return (0 == _access(path, mode));
}

namespace {

struct SkWinHandleInfo {
    uint32_t vol;
    uint32_t low;
    uint32_t high;
};

static bool sk_win_handle_info(FILE* f, SkWinHandleInfo* out) {
    int fileno = _fileno(f);
    if (fileno < 0) {
        return false;
    }
    HANDLE file = (HANDLE)_get_osfhandle(fileno);
    if (INVALID_HANDLE_VALUE == file) {
        return false;
    }
    BY_HANDLE_FILE_INFORMATION info;
    if (0 == GetFileInformationByHandle(file, &info)) {
        return false;
    }
    out->vol = info.dwVolumeSerialNumber;
    out->low = info.nFileIndexLow;
    out->high = info.nFileIndexHigh;
    return true;
}

class [[nodiscard]] SkAutoNullKernelHandle : SkNoncopyable {
public:
    explicit SkAutoNullKernelHandle(const HANDLE handle) : fHandle(handle) {}
    ~SkAutoNullKernelHandle() { CloseHandle(fHandle); }
    operator HANDLE() const { return fHandle; }
    bool isValid() const { return SkToBool(fHandle); }
private:
    HANDLE fHandle;
};

struct SkOSFileIterData {
    WinPortsOsFileIter* fRustIter = nullptr;
};
static_assert(sizeof(SkOSFileIterData) <= SkOSFile::Iter::kStorageSize, "not_enough_space");

static bool get_the_file(HANDLE handle, SkString* name, WIN32_FIND_DATAW* dataPtr, bool getDir) {
    WIN32_FIND_DATAW data;

    if (nullptr == dataPtr) {
        if (::FindNextFileW(handle, &data)) {
            dataPtr = &data;
        } else {
            return false;
        }
    }

    for (;;) {
        if (skia_rs_win_ports_os_iter_accept_entry(
                    dataPtr->dwFileAttributes,
                    reinterpret_cast<const uint16_t*>(dataPtr->cFileName),
                    getDir)) {
            break;
        }
        if (!::FindNextFileW(handle, dataPtr)) {
            return false;
        }
    }

    if (name) {
        WinPortsBytes utf8{nullptr, 0, 0};
        skia_rs_win_ports_utf16_nul_to_utf8(
                reinterpret_cast<const uint16_t*>(dataPtr->cFileName), MAX_PATH, &utf8);
        if (utf8.ptr && utf8.len > 0) {
            name->set(reinterpret_cast<const char*>(utf8.ptr), utf8.len);
        } else {
            name->reset();
        }
        skia_rs_win_ports_free_bytes(utf8);
    }
    return true;
}

}  // namespace

bool sk_fidentical(FILE* a, FILE* b) {
    SkWinHandleInfo aInfo, bInfo;
    if (!sk_win_handle_info(a, &aInfo) || !sk_win_handle_info(b, &bInfo)) {
        return false;
    }
    return skia_rs_win_ports_file_ids_identical(
            aInfo.vol, aInfo.low, aInfo.high, bInfo.vol, bInfo.low, bInfo.high);
}

void sk_fmunmap(const void* addr, size_t) {
    UnmapViewOfFile(addr);
}

void* sk_fdmmap(int fileno, size_t* length) {
    HANDLE file = (HANDLE)_get_osfhandle(fileno);
    if (INVALID_HANDLE_VALUE == file) {
        return nullptr;
    }

    LARGE_INTEGER fileSize;
    if (0 == GetFileSizeEx(file, &fileSize)) {
        return nullptr;
    }

    size_t validLen = 0;
    if (!skia_rs_win_ports_validate_mmap_size(fileSize.QuadPart, &validLen)) {
        return nullptr;
    }

    SkAutoNullKernelHandle mmap(CreateFileMapping(file, nullptr, PAGE_READONLY, 0, 0, nullptr));
    if (!mmap.isValid()) {
        return nullptr;
    }

    void* addr = MapViewOfFile(mmap, FILE_MAP_READ, 0, 0, 0);
    if (nullptr == addr) {
        return nullptr;
    }

    *length = validLen;
    return addr;
}

int sk_fileno(FILE* f) {
    return _fileno(f);
}

void* sk_fmmap(FILE* f, size_t* length) {
    int fileno = sk_fileno(f);
    if (fileno < 0) {
        return nullptr;
    }
    return sk_fdmmap(fileno, length);
}

size_t sk_qread(FILE* file, void* buffer, size_t count, size_t offset) {
    int fileno = sk_fileno(file);
    HANDLE fileHandle = (HANDLE)_get_osfhandle(fileno);
    if (INVALID_HANDLE_VALUE == fileHandle) {
        return SIZE_MAX;
    }

    OVERLAPPED overlapped;
    std::memset(&overlapped, 0, sizeof(overlapped));
    uint32_t offLow = 0;
    uint32_t offHigh = 0;
    uint32_t dwordCount = 0;
    skia_rs_win_ports_qread_params(
            static_cast<uint64_t>(offset), count, &offLow, &offHigh, &dwordCount);
    overlapped.Offset = offLow;
    overlapped.OffsetHigh = offHigh;

    DWORD bytesRead = 0;
    BOOL ok = ReadFile(fileHandle, buffer, dwordCount, &bytesRead, &overlapped);
    DWORD err = ok ? 0 : GetLastError();
    return skia_rs_win_ports_qread_interpret(ok != 0, bytesRead, err);
}

SkOSFile::Iter::Iter() {
    auto* self = new (fSelf) SkOSFileIterData;
    self->fRustIter = skia_rs_win_ports_os_iter_create();
}

SkOSFile::Iter::Iter(const char path[], const char suffix[]) {
    auto* self = new (fSelf) SkOSFileIterData;
    self->fRustIter = skia_rs_win_ports_os_iter_create();
    this->reset(path, suffix);
}

SkOSFile::Iter::~Iter() {
    SkOSFileIterData& self = *reinterpret_cast<SkOSFileIterData*>(fSelf);
    if (self.fRustIter) {
        HANDLE h = reinterpret_cast<HANDLE>(skia_rs_win_ports_os_iter_get_handle(self.fRustIter));
        if (h && h != INVALID_HANDLE_VALUE) {
            ::FindClose(h);
        }
        skia_rs_win_ports_os_iter_destroy(self.fRustIter);
        self.fRustIter = nullptr;
    }
    self.~SkOSFileIterData();
}

void SkOSFile::Iter::reset(const char path[], const char suffix[]) {
    SkOSFileIterData& self = *reinterpret_cast<SkOSFileIterData*>(fSelf);
    HANDLE h = reinterpret_cast<HANDLE>(skia_rs_win_ports_os_iter_get_handle(self.fRustIter));
    if (h && h != INVALID_HANDLE_VALUE) {
        ::FindClose(h);
    }
    skia_rs_win_ports_os_iter_reset(self.fRustIter, path ? path : "", suffix ? suffix : "");
}

bool SkOSFile::Iter::next(SkString* name, bool getDir) {
    SkOSFileIterData& self = *reinterpret_cast<SkOSFileIterData*>(fSelf);
    WIN32_FIND_DATAW data;
    WIN32_FIND_DATAW* dataPtr = nullptr;

    HANDLE h = reinterpret_cast<HANDLE>(skia_rs_win_ports_os_iter_get_handle(self.fRustIter));
    if (h == nullptr) {
        size_t patLen = 0;
        const uint16_t* pat = skia_rs_win_ports_os_iter_pattern(self.fRustIter, &patLen);
        if (!pat || patLen == 0) {
            return false;
        }
        h = ::FindFirstFileW(reinterpret_cast<LPCWSTR>(pat), &data);
        skia_rs_win_ports_os_iter_set_handle(self.fRustIter, reinterpret_cast<uintptr_t>(h));
        if (h != nullptr && h != INVALID_HANDLE_VALUE) {
            dataPtr = &data;
        }
    }
    return h != INVALID_HANDLE_VALUE && get_the_file(h, name, dataPtr, getDir);
}

// ============================================================================
// SkLog_win.cpp
// ============================================================================

void SkLogVAList(SkLogPriority priority, const char format[], va_list args) {
    (void)priority;
    static constexpr size_t kBufferSize = 2048;
    char buffer[kBufferSize + 1];
    va_list args_copy;

    va_copy(args_copy, args);
    vfprintf(stderr, format, args_copy);
    va_end(args_copy);
    fflush(stderr);

    int written = vsnprintf(buffer, kBufferSize, format, args);
    size_t msgLen = written > 0 ? static_cast<size_t>(written) : 0;
    if (msgLen > kBufferSize) {
        msgLen = kBufferSize;
    }

    WinPortsBytes out{nullptr, 0, 0};
    skia_rs_win_ports_prepare_log_buffer(buffer, msgLen, &out);
    if (out.ptr) {
        OutputDebugStringA(reinterpret_cast<const char*>(out.ptr));
    }
    skia_rs_win_ports_free_bytes(out);
}

// ============================================================================
// SkGetExecutablePath_win.cpp
// ============================================================================

std::string SkGetExecutablePath() {
    char executableFileBuf[MAX_PATH];
    DWORD executablePathLen = GetModuleFileNameA(nullptr, executableFileBuf, MAX_PATH);
    WinPortsBytes out{nullptr, 0, 0};
    skia_rs_win_ports_sanitize_exec_path(executableFileBuf, MAX_PATH, executablePathLen, &out);
    std::string result = (out.ptr && out.len > 0)
            ? std::string(reinterpret_cast<const char*>(out.ptr), out.len)
            : std::string();
    skia_rs_win_ports_free_bytes(out);
    return result;
}

#endif  // defined(SK_BUILD_FOR_WIN)
