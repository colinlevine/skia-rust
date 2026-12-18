/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/utils/win/SkAutoCoInitialize.cpp
 *   - src/utils/win/SkDWrite.cpp
 *   - src/utils/win/SkDWriteFontFileStream.cpp
 *   - src/utils/win/SkDWriteGeometrySink.cpp
 *   - src/utils/win/SkHRESULT.cpp
 *   - src/utils/win/SkIStream.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "include/core/SkPathBuilder.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"
#include "src/utils/win/SkAutoCoInitialize.h"
#include "src/utils/win/SkDWrite.h"
#include "src/utils/win/SkDWriteFontFileStream.h"
#include "src/utils/win/SkDWriteGeometrySink.h"
#include "src/utils/win/SkHRESULT.h"
#include "src/utils/win/SkIStream.h"
#include "src/utils/win/SkObjBase.h"
#include "src/utils/win/SkTScopedComPtr.h"

#include <cstring>
#include <d2d1.h>
#include <dwrite.h>
#include <objbase.h>
#include <winerror.h>

using namespace skia_private;

#if defined(__clang__)
    #pragma clang diagnostic push
    #pragma clang diagnostic ignored "-Wcast-function-type"
#endif

namespace {

static void apply_path_cmds(SkPathBuilder* builder, const WinPortsPathCmdBuf& cmds) {
    if (!cmds.ptr || cmds.len == 0) {
        return;
    }
    for (size_t i = 0; i < cmds.len; ++i) {
        const WinPortsPathCmd& c = cmds.ptr[i];
        switch (c.verb) {
            case 0: builder->moveTo(c.x0, c.y0); break;
            case 1: builder->lineTo(c.x0, c.y0); break;
            case 2: builder->quadTo(c.x0, c.y0, c.x1, c.y1); break;
            case 3: builder->cubicTo(c.x0, c.y0, c.x1, c.y1, c.x2, c.y2); break;
            case 4: builder->close(); break;
            default: break;
        }
    }
}

}  // namespace

// ============================================================================
// SkAutoCoInitialize.cpp
// ============================================================================

SkAutoCoInitialize::SkAutoCoInitialize()
    : fHR(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)) {}

SkAutoCoInitialize::~SkAutoCoInitialize() {
    if (skia_rs_win_ports_co_init_should_uninit(static_cast<int32_t>(this->fHR))) {
        CoUninitialize();
    }
}

bool SkAutoCoInitialize::succeeded() {
    return skia_rs_win_ports_co_init_succeeded(static_cast<int32_t>(this->fHR));
}

// ============================================================================
// SkHRESULT.cpp
// ============================================================================

void SkTraceHR(const char* file, unsigned long line, HRESULT hr, const char* msg) {
    LPSTR errorText = nullptr;
    FormatMessageA(FORMAT_MESSAGE_ALLOCATE_BUFFER |
                   FORMAT_MESSAGE_FROM_SYSTEM |
                   FORMAT_MESSAGE_IGNORE_INSERTS,
                   nullptr,
                   hr,
                   MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT),
                   reinterpret_cast<LPSTR>(&errorText),
                   0,
                   nullptr);

    WinPortsBytes out{nullptr, 0, 0};
    skia_rs_win_ports_format_trace_hr(
            file ? file : "",
            static_cast<uint32_t>(line),
            static_cast<int32_t>(hr),
            msg,
            errorText,
            &out);
    if (out.ptr) {
        SkDebugf("%s", reinterpret_cast<const char*>(out.ptr));
    }
    skia_rs_win_ports_free_bytes(out);

    if (errorText) {
        LocalFree(errorText);
    }
}

// ============================================================================
// SkDWrite.cpp
// ============================================================================

static IDWriteFactory* gDWriteFactory = nullptr;

static void release_dwrite_factory() {
    if (gDWriteFactory) {
        gDWriteFactory->Release();
    }
}

static void create_dwrite_factory(IDWriteFactory** factory) {
    using DWriteCreateFactoryProc = decltype(DWriteCreateFactory)*;
    DWriteCreateFactoryProc dWriteCreateFactoryProc = reinterpret_cast<DWriteCreateFactoryProc>(
            GetProcAddress(
                    LoadLibraryExW(L"DWriteCore.dll", NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS),
                    "DWriteCoreCreateFactory"));

    if (!dWriteCreateFactoryProc) {
        dWriteCreateFactoryProc = reinterpret_cast<DWriteCreateFactoryProc>(
                GetProcAddress(
                        LoadLibraryExW(L"dwrite.dll", NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS),
                        "DWriteCreateFactory"));
    }

    if (!dWriteCreateFactoryProc) {
        HRESULT hr = static_cast<HRESULT>(skia_rs_win_ports_proc_not_found_hr(GetLastError()));
        HRVM(hr, "Could not get DWriteCreateFactory proc.");
    }

    HRVM(dWriteCreateFactoryProc(DWRITE_FACTORY_TYPE_SHARED,
                                 __uuidof(IDWriteFactory),
                                 reinterpret_cast<IUnknown**>(factory)),
         "Could not create DirectWrite factory.");
    atexit(release_dwrite_factory);
}

IDWriteFactory* sk_get_dwrite_factory() {
    static SkOnce once;
    once(create_dwrite_factory, &gDWriteFactory);
    return gDWriteFactory;
}

HRESULT sk_cstring_to_wchar(const char* skname, SkSMallocWCHAR* name) {
    WinPortsU16Buf u16{nullptr, 0, 0};
    if (!skia_rs_win_ports_utf8_to_utf16_nul(skname, &u16) || !u16.ptr || u16.len == 0) {
        skia_rs_win_ports_free_u16_buf(u16);
        HRM(E_INVALIDARG, "Could not convert utf-8 to wchar.");
    }
    name->reset(u16.len);
    std::memcpy(name->get(), u16.ptr, u16.len * sizeof(WCHAR));
    skia_rs_win_ports_free_u16_buf(u16);
    return S_OK;
}

HRESULT sk_wchar_to_skstring(WCHAR* name, int nameLen, SkString* skname) {
    if (nameLen <= 0 && nameLen != -1) {
        skname->reset();
        return S_OK;
    }
    WinPortsBytes utf8{nullptr, 0, 0};
    if (!skia_rs_win_ports_utf16_to_utf8(reinterpret_cast<const uint16_t*>(name), nameLen, &utf8)) {
        skia_rs_win_ports_free_bytes(utf8);
        HRM(E_FAIL, "Could not convert wchar to utf-8.");
    }
    if (utf8.ptr && utf8.len > 0) {
        skname->set(reinterpret_cast<const char*>(utf8.ptr), utf8.len);
    } else {
        skname->reset();
    }
    skia_rs_win_ports_free_bytes(utf8);
    return S_OK;
}

HRESULT sk_get_locale_string(IDWriteLocalizedStrings* names,
                             const WCHAR* preferedLocale,
                             SkString* skname) {
    UINT32 nameIndex = 0;
    if (preferedLocale) {
        BOOL nameExists = FALSE;
        (void)names->FindLocaleName(preferedLocale, &nameIndex, &nameExists);
        if (!nameExists) {
            nameIndex = 0;
        }
    }

    UINT32 nameLen = 0;
    HRM(names->GetStringLength(nameIndex, &nameLen), "Could not get name length.");

    SkSMallocWCHAR name(nameLen + 1);
    HRM(names->GetString(nameIndex, name.get(), nameLen + 1), "Could not get string.");

    HR(sk_wchar_to_skstring(name.get(), static_cast<int>(nameLen), skname));
    return S_OK;
}

HRESULT SkGetGetUserDefaultLocaleNameProc(SkGetUserDefaultLocaleNameProc* proc) {
    *proc = reinterpret_cast<SkGetUserDefaultLocaleNameProc>(GetProcAddress(
            LoadLibraryExW(L"Kernel32.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32),
            "GetUserDefaultLocaleName"));
    if (!*proc) {
        return static_cast<HRESULT>(skia_rs_win_ports_proc_not_found_hr(GetLastError()));
    }
    return S_OK;
}

// ============================================================================
// SkDWriteFontFileStream.cpp
// ============================================================================

SkDWriteFontFileStream::SkDWriteFontFileStream(IDWriteFontFileStream* fontFileStream)
    : fFontFileStream(SkRefComPtr(fontFileStream))
    , fPos(0)
    , fLockedMemory(nullptr)
    , fFragmentLock(nullptr) {}

SkDWriteFontFileStream::~SkDWriteFontFileStream() {
    if (fFragmentLock) {
        fFontFileStream->ReleaseFileFragment(fFragmentLock);
    }
}

size_t SkDWriteFontFileStream::read(void* buffer, size_t size) {
    if (nullptr == buffer) {
        size_t fileSize = this->getLength();
        return skia_rs_win_ports_dw_stream_skip_val(&fPos, fileSize, size);
    }

    const void* start = nullptr;
    void* fragmentLock = nullptr;
    HRESULT hr = fFontFileStream->ReadFileFragment(&start, fPos, size, &fragmentLock);
    if (SUCCEEDED(hr)) {
        std::memcpy(buffer, start, size);
        fFontFileStream->ReleaseFileFragment(fragmentLock);
        fPos += size;
        return size;
    }

    size_t fileSize = this->getLength();
    size_t clampedRead = 0;
    if (!skia_rs_win_ports_dw_stream_fallback_read_val(fPos, fileSize, size, &clampedRead)) {
        return 0;
    }

    hr = fFontFileStream->ReadFileFragment(&start, fPos, clampedRead, &fragmentLock);
    if (SUCCEEDED(hr)) {
        std::memcpy(buffer, start, clampedRead);
        fFontFileStream->ReleaseFileFragment(fragmentLock);
        fPos = fileSize;
        return clampedRead;
    }

    return 0;
}

bool SkDWriteFontFileStream::isAtEnd() const {
    return fPos == this->getLength();
}

bool SkDWriteFontFileStream::rewind() {
    fPos = 0;
    return true;
}

SkDWriteFontFileStream* SkDWriteFontFileStream::onDuplicate() const {
    return new SkDWriteFontFileStream(fFontFileStream.get());
}

size_t SkDWriteFontFileStream::getPosition() const {
    return fPos;
}

bool SkDWriteFontFileStream::seek(size_t position) {
    size_t length = this->getLength();
    skia_rs_win_ports_dw_stream_seek_val(&fPos, length, position);
    return true;
}

bool SkDWriteFontFileStream::move(long offset) {
    size_t length = this->getLength();
    skia_rs_win_ports_dw_stream_move_val(&fPos, length, static_cast<int64_t>(offset));
    return true;
}

SkDWriteFontFileStream* SkDWriteFontFileStream::onFork() const {
    std::unique_ptr<SkDWriteFontFileStream> that(this->duplicate());
    that->seek(fPos);
    return that.release();
}

size_t SkDWriteFontFileStream::getLength() const {
    UINT64 realFileSize = 0;
    fFontFileStream->GetFileSize(&realFileSize);
    if (!SkTFitsIn<size_t>(realFileSize)) {
        return 0;
    }
    return static_cast<size_t>(realFileSize);
}

const void* SkDWriteFontFileStream::getMemoryBase() {
    if (fLockedMemory) {
        return fLockedMemory;
    }

    UINT64 fileSize = 0;
    HRNM(fFontFileStream->GetFileSize(&fileSize), "Could not get file size");
    HRNM(fFontFileStream->ReadFileFragment(&fLockedMemory, 0, fileSize, &fFragmentLock),
         "Could not lock file fragment.");
    return fLockedMemory;
}

HRESULT SkDWriteFontFileStreamWrapper::Create(
        SkStreamAsset* stream,
        SkDWriteFontFileStreamWrapper** streamFontFileStream) {
    *streamFontFileStream = new SkDWriteFontFileStreamWrapper(stream);
    if (nullptr == *streamFontFileStream) {
        return E_OUTOFMEMORY;
    }
    return S_OK;
}

SkDWriteFontFileStreamWrapper::SkDWriteFontFileStreamWrapper(SkStreamAsset* stream)
    : fRefCount(1), fStream(stream) {}

SK_STDMETHODIMP SkDWriteFontFileStreamWrapper::QueryInterface(REFIID iid, void** ppvObject) {
    if (iid == IID_IUnknown || iid == __uuidof(IDWriteFontFileStream)) {
        *ppvObject = this;
        AddRef();
        return S_OK;
    }
    *ppvObject = nullptr;
    return E_NOINTERFACE;
}

SK_STDMETHODIMP_(ULONG) SkDWriteFontFileStreamWrapper::AddRef() {
    return InterlockedIncrement(&fRefCount);
}

SK_STDMETHODIMP_(ULONG) SkDWriteFontFileStreamWrapper::Release() {
    ULONG newCount = InterlockedDecrement(&fRefCount);
    if (0 == newCount) {
        delete this;
    }
    return newCount;
}

SK_STDMETHODIMP SkDWriteFontFileStreamWrapper::ReadFileFragment(
        void const** fragmentStart,
        UINT64 fileOffset,
        UINT64 fragmentSize,
        void** fragmentContext) {
    UINT64 fileSize = 0;
    this->GetFileSize(&fileSize);
    if (!skia_rs_win_ports_dw_stream_validate_fragment(fileSize, fileOffset, fragmentSize)) {
        *fragmentStart = nullptr;
        *fragmentContext = nullptr;
        return E_FAIL;
    }

    const void* data = fStream->getMemoryBase();
    if (data) {
        *fragmentStart = static_cast<BYTE const*>(data) + static_cast<size_t>(fileOffset);
        *fragmentContext = nullptr;
    } else {
        SkAutoMutexExclusive ama(fStreamMutex);
        *fragmentStart = nullptr;
        *fragmentContext = nullptr;

        if (!fStream->seek(static_cast<size_t>(fileOffset))) {
            return E_FAIL;
        }
        AutoTMalloc<uint8_t> streamData(static_cast<size_t>(fragmentSize));
        if (fStream->read(streamData.get(), static_cast<size_t>(fragmentSize)) != fragmentSize) {
            return E_FAIL;
        }
        *fragmentStart = streamData.get();
        *fragmentContext = streamData.release();
    }
    return S_OK;
}

SK_STDMETHODIMP_(void) SkDWriteFontFileStreamWrapper::ReleaseFileFragment(void* fragmentContext) {
    sk_free(fragmentContext);
}

SK_STDMETHODIMP SkDWriteFontFileStreamWrapper::GetFileSize(UINT64* fileSize) {
    *fileSize = fStream->getLength();
    return S_OK;
}

SK_STDMETHODIMP SkDWriteFontFileStreamWrapper::GetLastWriteTime(UINT64* lastWriteTime) {
    *lastWriteTime = 0;
    return E_NOTIMPL;
}

// ============================================================================
// SkDWriteGeometrySink.cpp
// ============================================================================

SkDWriteGeometrySink::SkDWriteGeometrySink(SkPathBuilder* builder)
    : fRefCount{1}, fBuilder{builder}, fStarted{false}, fCurrent{0, 0} {}

SkDWriteGeometrySink::~SkDWriteGeometrySink() {}

SK_STDMETHODIMP SkDWriteGeometrySink::QueryInterface(REFIID iid, void** object) {
    if (nullptr == object) {
        return E_INVALIDARG;
    }
    if (iid == __uuidof(IUnknown) || iid == __uuidof(IDWriteGeometrySink)) {
        *object = static_cast<IDWriteGeometrySink*>(this);
        this->AddRef();
        return S_OK;
    }
    *object = nullptr;
    return E_NOINTERFACE;
}

SK_STDMETHODIMP_(ULONG) SkDWriteGeometrySink::AddRef(void) {
    return static_cast<ULONG>(InterlockedIncrement(&fRefCount));
}

SK_STDMETHODIMP_(ULONG) SkDWriteGeometrySink::Release(void) {
    ULONG res = static_cast<ULONG>(InterlockedDecrement(&fRefCount));
    if (0 == res) {
        delete this;
    }
    return res;
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::SetFillMode(D2D1_FILL_MODE fillMode) {
    int32_t mapped = skia_rs_win_ports_dw_geom_fill_mode(static_cast<uint32_t>(fillMode));
    if (mapped >= 0) {
        fBuilder->setFillType(static_cast<SkPathFillType>(mapped));
    } else {
        SkDEBUGFAIL("Unknown D2D1_FILL_MODE.");
    }
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::SetSegmentFlags(D2D1_PATH_SEGMENT vertexFlags) {
    if (vertexFlags == D2D1_PATH_SEGMENT_NONE ||
        vertexFlags == D2D1_PATH_SEGMENT_FORCE_ROUND_LINE_JOIN) {
        SkDEBUGFAIL("Invalid D2D1_PATH_SEGMENT value.");
    }
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::BeginFigure(D2D1_POINT_2F startPoint,
                                                         D2D1_FIGURE_BEGIN figureBegin) {
    if (figureBegin == D2D1_FIGURE_BEGIN_HOLLOW) {
        SkDEBUGFAIL("Invalid D2D1_FIGURE_BEGIN value.");
    }
    fStarted = false;
    fCurrent = startPoint;
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::AddLines(const D2D1_POINT_2F* points,
                                                      UINT pointsCount) {
    if (!points || pointsCount == 0) {
        return;
    }
    static_assert(sizeof(D2D1_POINT_2F) == 2 * sizeof(float), "D2D1_POINT_2F layout");
    WinPortsPathCmdBuf cmds{nullptr, 0, 0};
    skia_rs_win_ports_dw_geom_add_lines_val(
            &fStarted,
            &fCurrent.x,
            &fCurrent.y,
            reinterpret_cast<const float*>(points),
            static_cast<size_t>(pointsCount),
            &cmds);
    apply_path_cmds(fBuilder.get(), cmds);
    skia_rs_win_ports_free_path_cmds(cmds);
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::AddBeziers(const D2D1_BEZIER_SEGMENT* beziers,
                                                        UINT beziersCount) {
    if (!beziers || beziersCount == 0) {
        return;
    }
    static_assert(sizeof(D2D1_BEZIER_SEGMENT) == 6 * sizeof(float), "D2D1_BEZIER_SEGMENT layout");
    WinPortsPathCmdBuf cmds{nullptr, 0, 0};
    skia_rs_win_ports_dw_geom_add_beziers_val(
            &fStarted,
            &fCurrent.x,
            &fCurrent.y,
            reinterpret_cast<const float*>(beziers),
            static_cast<size_t>(beziersCount),
            &cmds);
    apply_path_cmds(fBuilder.get(), cmds);
    skia_rs_win_ports_free_path_cmds(cmds);
}

SK_STDMETHODIMP_(void) SkDWriteGeometrySink::EndFigure(D2D1_FIGURE_END) {
    if (fStarted) {
        fBuilder->close();
    }
}

SK_STDMETHODIMP SkDWriteGeometrySink::Close() {
    return S_OK;
}

HRESULT SkDWriteGeometrySink::Create(SkPathBuilder* builder,
                                     IDWriteGeometrySink** geometryToPath) {
    *geometryToPath = new SkDWriteGeometrySink(builder);
    return S_OK;
}

// ============================================================================
// SkIStream.cpp
// ============================================================================

SkBaseIStream::SkBaseIStream() : _refcount(1) {}
SkBaseIStream::~SkBaseIStream() {}

SK_STDMETHODIMP SkBaseIStream::QueryInterface(REFIID iid, void** ppvObject) {
    if (nullptr == ppvObject) {
        return E_INVALIDARG;
    }
    if (iid == __uuidof(IUnknown) ||
        iid == __uuidof(IStream) ||
        iid == __uuidof(ISequentialStream)) {
        *ppvObject = static_cast<IStream*>(this);
        AddRef();
        return S_OK;
    }
    *ppvObject = nullptr;
    return E_NOINTERFACE;
}

SK_STDMETHODIMP_(ULONG) SkBaseIStream::AddRef() {
    return (ULONG)InterlockedIncrement(&_refcount);
}

SK_STDMETHODIMP_(ULONG) SkBaseIStream::Release() {
    ULONG res = (ULONG)InterlockedDecrement(&_refcount);
    if (0 == res) {
        delete this;
    }
    return res;
}

SK_STDMETHODIMP SkBaseIStream::Read(void*, ULONG, ULONG*) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::Write(void const*, ULONG, ULONG*) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::SetSize(ULARGE_INTEGER) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::CopyTo(IStream*, ULARGE_INTEGER, ULARGE_INTEGER*, ULARGE_INTEGER*) {
    return E_NOTIMPL;
}
SK_STDMETHODIMP SkBaseIStream::Commit(DWORD) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::Revert() { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::LockRegion(ULARGE_INTEGER, ULARGE_INTEGER, DWORD) {
    return E_NOTIMPL;
}
SK_STDMETHODIMP SkBaseIStream::UnlockRegion(ULARGE_INTEGER, ULARGE_INTEGER, DWORD) {
    return E_NOTIMPL;
}
SK_STDMETHODIMP SkBaseIStream::Clone(IStream**) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::Seek(LARGE_INTEGER, DWORD, ULARGE_INTEGER*) { return E_NOTIMPL; }
SK_STDMETHODIMP SkBaseIStream::Stat(STATSTG*, DWORD) { return E_NOTIMPL; }

SkIStream::SkIStream(std::unique_ptr<SkStreamAsset> stream)
    : SkBaseIStream()
    , fSkStream(std::move(stream))
    , fLocation() {
    this->fSkStream->rewind();
}

SkIStream::~SkIStream() {}

HRESULT SkIStream::CreateFromSkStream(std::unique_ptr<SkStreamAsset> stream, IStream** ppStream) {
    if (nullptr == stream) {
        return E_INVALIDARG;
    }
    *ppStream = new SkIStream(std::move(stream));
    return S_OK;
}

SK_STDMETHODIMP SkIStream::Read(void* pv, ULONG cb, ULONG* pcbRead) {
    ULONG actual = static_cast<ULONG>(this->fSkStream->read(pv, cb));
    *pcbRead = actual;
    uint64_t loc = this->fLocation.QuadPart;
    HRESULT hr = static_cast<HRESULT>(skia_rs_win_ports_istream_read_step(&loc, cb, actual));
    this->fLocation.QuadPart = loc;
    return hr;
}

SK_STDMETHODIMP SkIStream::Write(void const*, ULONG, ULONG*) {
    return STG_E_CANTSAVE;
}

SK_STDMETHODIMP SkIStream::Seek(LARGE_INTEGER liDistanceToMove,
                                DWORD dwOrigin,
                                ULARGE_INTEGER* lpNewFilePointer) {
    WinPortsIStreamSeekPlan plan = skia_rs_win_ports_istream_plan_seek_val(
            this->fLocation.QuadPart,
            liDistanceToMove.QuadPart,
            dwOrigin,
            this->fSkStream->getLength());

    bool rewindOk = true;
    size_t actualSkipped = 0;
    if (plan.action == 0) {
        rewindOk = this->fSkStream->rewind();
        if (rewindOk) {
            actualSkipped = this->fSkStream->skip(plan.skip_bytes);
        }
    } else if (plan.action == 1) {
        actualSkipped = this->fSkStream->skip(plan.skip_bytes);
    }

    uint64_t loc = this->fLocation.QuadPart;
    HRESULT hr = static_cast<HRESULT>(skia_rs_win_ports_istream_finish_seek_val(
            &loc, dwOrigin, rewindOk, plan.skip_bytes, actualSkipped));
    this->fLocation.QuadPart = loc;

    if (lpNewFilePointer) {
        lpNewFilePointer->QuadPart = this->fLocation.QuadPart;
    }
    return hr;
}

SK_STDMETHODIMP SkIStream::Stat(STATSTG* pStatstg, DWORD grfStatFlag) {
    HRESULT hr = static_cast<HRESULT>(skia_rs_win_ports_istream_validate_stat(grfStatFlag));
    if (FAILED(hr)) {
        return hr;
    }
    pStatstg->pwcsName = nullptr;
    pStatstg->cbSize.QuadPart = this->fSkStream->getLength();
    pStatstg->clsid = CLSID_NULL;
    pStatstg->type = STGTY_STREAM;
    pStatstg->grfMode = STGM_READ;
    return S_OK;
}

SkWIStream::SkWIStream(SkWStream* stream)
    : SkBaseIStream()
    , fSkWStream(stream) {}

SkWIStream::~SkWIStream() {
    if (this->fSkWStream) {
        this->fSkWStream->flush();
    }
}

HRESULT SkWIStream::CreateFromSkWStream(SkWStream* stream, IStream** ppStream) {
    *ppStream = new SkWIStream(stream);
    return S_OK;
}

SK_STDMETHODIMP SkWIStream::Write(void const* pv, ULONG cb, ULONG* pcbWritten) {
    bool wrote = this->fSkWStream->write(pv, cb);
    if (wrote) {
        *pcbWritten = cb;
        return S_OK;
    }
    *pcbWritten = 0;
    return S_FALSE;
}

SK_STDMETHODIMP SkWIStream::Commit(DWORD) {
    this->fSkWStream->flush();
    return S_OK;
}

SK_STDMETHODIMP SkWIStream::Stat(STATSTG* pStatstg, DWORD grfStatFlag) {
    HRESULT hr = static_cast<HRESULT>(skia_rs_win_ports_istream_validate_stat(grfStatFlag));
    if (FAILED(hr)) {
        return hr;
    }
    pStatstg->pwcsName = nullptr;
    pStatstg->cbSize.QuadPart = 0;
    pStatstg->clsid = CLSID_NULL;
    pStatstg->type = STGTY_STREAM;
    pStatstg->grfMode = STGM_WRITE;
    return S_OK;
}

#if defined(__clang__)
    #pragma clang diagnostic pop
#endif

#endif  // defined(SK_BUILD_FOR_WIN)
