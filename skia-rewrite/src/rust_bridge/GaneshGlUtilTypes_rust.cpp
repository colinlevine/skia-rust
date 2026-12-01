/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`):
//   - src/gpu/ganesh/gl/GrGLUtil.cpp
//   - src/gpu/ganesh/gl/GrGLGLSL.cpp
//   - src/gpu/ganesh/gl/GrGLTypesPriv.cpp
//   - src/gpu/ganesh/gl/GrGLBackendSurface.cpp
//   - src/gpu/ganesh/gl/GrGLExtensions.cpp

#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/gl/GrGLBackendSurface.h"
#include "include/gpu/ganesh/gl/GrGLExtensions.h"
#include "include/gpu/ganesh/gl/GrGLFunctions.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkTSort.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/gl/GrGLBackendSurfacePriv.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLGLSL.h"
#include "src/gpu/ganesh/gl/GrGLTypesPriv.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/sksl/SkSLGLSL.h"

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

using namespace skia_private;

namespace {

struct FfiGlDriverInfo {
    uint32_t standard;
    uint32_t version;
    uint32_t glsl_version;
    uint32_t vendor;
    uint32_t renderer;
    uint32_t driver;
    uint64_t driver_version;

    uint32_t angle_backend;
    uint32_t angle_vendor;
    uint32_t angle_renderer;
    uint32_t angle_driver;
    uint64_t angle_driver_version;

    uint32_t webgl_vendor;
    uint32_t webgl_renderer;

    bool is_over_command_buffer;
    bool is_running_over_virgl;
};

struct FfiSamplerOverriddenState {
    uint32_t min_filter;
    uint32_t mag_filter;
    uint32_t wrap_s;
    uint32_t wrap_t;
    float min_lod;
    float max_lod;
    float max_aniso;
    bool border_color_invalid;
};

struct FfiNonsamplerState {
    int32_t base_mipmap_level;
    int32_t max_mipmap_level;
    bool swizzle_is_rgba;
};

struct FfiGlTextureSpecFields {
    uint32_t target;
    uint32_t format;
};

struct FfiGlSurfaceInfoFields {
    uint32_t sample_count;
    uint32_t level_count;
    bool is_protected;
    uint32_t target;
    uint32_t format;
};

using FfiEmitExtFn = void (*)(void*, const uint8_t*, size_t);

extern "C" {
uint32_t skia_rs_ganesh_gl_core_get_standard_from_string(const char* version_str);
uint32_t skia_rs_ganesh_gl_core_get_version_from_string(const char* version_str);
FfiGlDriverInfo skia_rs_ganesh_gl_core_get_driver_info(uint32_t standard,
                                                       const char* version_str,
                                                       const char* sl_version_str,
                                                       const char* renderer_str,
                                                       const char* vendor_str,
                                                       bool has_nv_path_rendering,
                                                       bool has_webgl_debug_renderer_info,
                                                       const char* webgl_vendor_str,
                                                       const char* webgl_renderer_str,
                                                       bool is_android);
bool skia_rs_ganesh_gl_core_get_glsl_generation(const FfiGlDriverInfo* info, uint32_t* out_gen);
uint32_t skia_rs_ganesh_gl_core_to_stencil_func(uint16_t test);
bool skia_rs_ganesh_gl_core_format_is_compressed(uint32_t format);

FfiSamplerOverriddenState skia_rs_ganesh_gl_core_sampler_state_default();
FfiSamplerOverriddenState skia_rs_ganesh_gl_core_sampler_state_invalidated();
FfiNonsamplerState skia_rs_ganesh_gl_core_nonsampler_state_default();
FfiNonsamplerState skia_rs_ganesh_gl_core_nonsampler_state_invalidated();
FfiGlSurfaceInfoFields skia_rs_ganesh_gl_core_texture_spec_to_surface_info(
        FfiGlTextureSpecFields spec, uint32_t sample_count, uint32_t level_count,
        bool is_protected);

int32_t skia_rs_ganesh_gl_core_target_to_gr_target(uint32_t target);
uint32_t skia_rs_ganesh_gl_core_format_enum_to_compression_type(uint32_t gl_format);
uint32_t skia_rs_ganesh_gl_core_external_backend_format_enum();
int32_t skia_rs_ganesh_gl_core_backend_rt_sample_count(int32_t sample_cnt);

bool skia_rs_ganesh_gl_core_should_use_indexed_extensions(uint32_t standard, uint32_t version);
void skia_rs_ganesh_gl_core_parse_space_sep_extensions(const char* input,
                                                       FfiEmitExtFn cb,
                                                       void* ctx);
int32_t skia_rs_ganesh_gl_core_find_extension_sorted(const uint8_t* const* ptrs,
                                                     const size_t* lens,
                                                     size_t count,
                                                     const char* ext);
int32_t skia_rs_ganesh_gl_core_find_extension_insert_pos(const uint8_t* const* ptrs,
                                                         const size_t* lens,
                                                         size_t count,
                                                         const char* ext);
}  // extern "C"

FfiGlDriverInfo to_ffi_driver_info(const GrGLDriverInfo& info) {
    FfiGlDriverInfo out;
    out.standard = static_cast<uint32_t>(info.fStandard);
    out.version = info.fVersion;
    out.glsl_version = info.fGLSLVersion;
    out.vendor = static_cast<uint32_t>(info.fVendor);
    out.renderer = static_cast<uint32_t>(info.fRenderer);
    out.driver = static_cast<uint32_t>(info.fDriver);
    out.driver_version = info.fDriverVersion;
    out.angle_backend = static_cast<uint32_t>(info.fANGLEBackend);
    out.angle_vendor = static_cast<uint32_t>(info.fANGLEVendor);
    out.angle_renderer = static_cast<uint32_t>(info.fANGLERenderer);
    out.angle_driver = static_cast<uint32_t>(info.fANGLEDriver);
    out.angle_driver_version = info.fANGLEDriverVersion;
    out.webgl_vendor = static_cast<uint32_t>(info.fWebGLVendor);
    out.webgl_renderer = static_cast<uint32_t>(info.fWebGLRenderer);
    out.is_over_command_buffer = info.fIsOverCommandBuffer;
    out.is_running_over_virgl = info.fIsRunningOverVirgl;
    return out;
}

GrGLDriverInfo from_ffi_driver_info(const FfiGlDriverInfo& in) {
    GrGLDriverInfo info;
    info.fStandard = static_cast<GrGLStandard>(in.standard);
    info.fVersion = in.version;
    info.fGLSLVersion = in.glsl_version;
    info.fVendor = static_cast<GrGLVendor>(in.vendor);
    info.fRenderer = static_cast<GrGLRenderer>(in.renderer);
    info.fDriver = static_cast<GrGLDriver>(in.driver);
    info.fDriverVersion = in.driver_version;
    info.fANGLEBackend = static_cast<GrGLANGLEBackend>(in.angle_backend);
    info.fANGLEVendor = static_cast<GrGLVendor>(in.angle_vendor);
    info.fANGLERenderer = static_cast<GrGLRenderer>(in.angle_renderer);
    info.fANGLEDriver = static_cast<GrGLDriver>(in.angle_driver);
    info.fANGLEDriverVersion = in.angle_driver_version;
    info.fWebGLVendor = static_cast<GrGLVendor>(in.webgl_vendor);
    info.fWebGLRenderer = static_cast<GrGLRenderer>(in.webgl_renderer);
    info.fIsOverCommandBuffer = in.is_over_command_buffer;
    info.fIsRunningOverVirgl = in.is_running_over_virgl;
    return info;
}

inline bool extension_compare(const SkString& a, const SkString& b) {
    return strcmp(a.c_str(), b.c_str()) < 0;
}

void emit_extension_cb(void* ctx, const uint8_t* data, size_t len) {
    auto* out = static_cast<TArray<SkString>*>(ctx);
    out->push_back().set(reinterpret_cast<const char*>(data), len);
}

int find_ext_in_sorted(const TArray<SkString>& strings, const char ext[]) {
    if (strings.empty()) {
        return -1;
    }
    const size_t n = static_cast<size_t>(strings.size());
    std::vector<const uint8_t*> ptrs(n);
    std::vector<size_t> lens(n);
    for (size_t i = 0; i < n; ++i) {
        ptrs[i] = reinterpret_cast<const uint8_t*>(strings[i].c_str());
        lens[i] = strings[i].size();
    }
    return skia_rs_ganesh_gl_core_find_extension_sorted(ptrs.data(), lens.data(), n, ext);
}

GrTextureType gl_target_to_gr_target(GrGLenum target) {
    int32_t res = skia_rs_ganesh_gl_core_target_to_gr_target(target);
    if (res < 0) {
        SkUNREACHABLE;
    }
    return static_cast<GrTextureType>(res);
}

}  // namespace

// ============================================================================
// GrGLUtil.cpp
// ============================================================================

#if GR_GL_LOG_CALLS
bool gLogCallsGL = !!(GR_GL_LOG_CALLS_START);
#endif

#if GR_GL_CHECK_ERROR
bool gCheckErrorGL = !!(GR_GL_CHECK_ERROR_START);
#endif

GrGLStandard GrGLGetStandardInUseFromString(const char* versionString) {
    if (!versionString) {
        SkDebugf("nullptr GL version string.");
        return kNone_GrGLStandard;
    }
    return static_cast<GrGLStandard>(
            skia_rs_ganesh_gl_core_get_standard_from_string(versionString));
}

GrGLVersion GrGLGetVersionFromString(const char* versionString) {
    if (!versionString) {
        SkDebugf("nullptr GL version string.");
        return GR_GL_INVALID_VER;
    }
    return skia_rs_ganesh_gl_core_get_version_from_string(versionString);
}

GrGLVersion GrGLGetVersion(const GrGLInterface* gl) {
    SkASSERT(gl);
    const GrGLubyte* v;
    GR_GL_CALL_RET(gl, v, GetString(GR_GL_VERSION));
    return GrGLGetVersionFromString((const char*)v);
}

GrGLDriverInfo GrGLGetDriverInfo(const GrGLInterface* interface) {
    if (!interface) {
        return {};
    }
    SkASSERT(interface->fStandard != kNone_GrGLStandard);

    auto getString = [&](GrGLenum s) {
        const GrGLubyte* bytes = interface->fFunctions.fGetString(s);
        if (!bytes) {
            return "";
        }
        return reinterpret_cast<const char*>(bytes);
    };

    const char* const version   = getString(GR_GL_VERSION);
    const char* const slversion = getString(GR_GL_SHADING_LANGUAGE_VERSION);
    const char* const renderer  = getString(GR_GL_RENDERER);
    const char* const vendor    = getString(GR_GL_VENDOR);

    const bool hasNVPath = interface->fExtensions.has("GL_NV_path_rendering");
    const bool hasWebGLDebug = interface->fExtensions.has("WEBGL_debug_renderer_info");
    const char* webglVendor = "";
    const char* webglRenderer = "";
    // Only query unmasked WebGL strings when renderer mentions WebGL and extension is present,
    // matching original GrGLUtil.cpp lines 813-818 (never issuing invalid GL enums on desktop GL).
    if (hasWebGLDebug && strstr(renderer, "WebGL")) {
        webglVendor = getString(GR_UNMASKED_VENDOR_WEBGL);
        webglRenderer = getString(GR_UNMASKED_RENDERER_WEBGL);
    }

#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif

    FfiGlDriverInfo ffi = skia_rs_ganesh_gl_core_get_driver_info(
            static_cast<uint32_t>(interface->fStandard),
            version,
            slversion,
            renderer,
            vendor,
            hasNVPath,
            hasWebGLDebug,
            webglVendor,
            webglRenderer,
            kIsAndroid);
    return from_ffi_driver_info(ffi);
}

GrGLenum GrToGLStencilFunc(GrStencilTest test) {
    SkASSERT(test < (GrStencilTest)kGrStencilTestCount);
    return skia_rs_ganesh_gl_core_to_stencil_func(static_cast<uint16_t>(test));
}

bool GrGLFormatIsCompressed(GrGLFormat format) {
    return skia_rs_ganesh_gl_core_format_is_compressed(static_cast<uint32_t>(format));
}

// ============================================================================
// GrGLGLSL.cpp
// ============================================================================

bool GrGLGetGLSLGeneration(const GrGLDriverInfo& info, SkSL::GLSLGeneration* generation) {
    SkASSERT(generation);
    FfiGlDriverInfo ffi = to_ffi_driver_info(info);
    uint32_t outGen = 0;
    if (!skia_rs_ganesh_gl_core_get_glsl_generation(&ffi, &outGen)) {
        if (info.fGLSLVersion == GR_GLSL_INVALID_VER) {
            return false;
        }
        SK_ABORT("Unknown GL Standard");
    }
    *generation = static_cast<SkSL::GLSLGeneration>(outGen);
    return true;
}

// ============================================================================
// GrGLTypesPriv.cpp
// ============================================================================

GrGLTextureParameters::SamplerOverriddenState::SamplerOverriddenState() {
    FfiSamplerOverriddenState s = skia_rs_ganesh_gl_core_sampler_state_default();
    fMinFilter = s.min_filter;
    fMagFilter = s.mag_filter;
    fWrapS = s.wrap_s;
    fWrapT = s.wrap_t;
    fMinLOD = s.min_lod;
    fMaxLOD = s.max_lod;
    fMaxAniso = s.max_aniso;
    fBorderColorInvalid = s.border_color_invalid;
}

void GrGLTextureParameters::SamplerOverriddenState::invalidate() {
    FfiSamplerOverriddenState s = skia_rs_ganesh_gl_core_sampler_state_invalidated();
    fMinFilter = s.min_filter;
    fMagFilter = s.mag_filter;
    fWrapS = s.wrap_s;
    fWrapT = s.wrap_t;
    fMinLOD = s.min_lod;
    fMaxLOD = s.max_lod;
    fMaxAniso = s.max_aniso;
    fBorderColorInvalid = s.border_color_invalid;
}

GrGLTextureParameters::NonsamplerState::NonsamplerState() {
    FfiNonsamplerState s = skia_rs_ganesh_gl_core_nonsampler_state_default();
    fBaseMipMapLevel = s.base_mipmap_level;
    fMaxMipmapLevel = s.max_mipmap_level;
    fSwizzleIsRGBA = s.swizzle_is_rgba;
}

void GrGLTextureParameters::NonsamplerState::invalidate() {
    FfiNonsamplerState s = skia_rs_ganesh_gl_core_nonsampler_state_invalidated();
    fSwizzleIsRGBA = s.swizzle_is_rgba;
    fBaseMipMapLevel = s.base_mipmap_level;
    fMaxMipmapLevel = s.max_mipmap_level;
}

void GrGLTextureParameters::invalidate() {
    fSamplerOverriddenState.invalidate();
    fNonsamplerState.invalidate();
}

void GrGLTextureParameters::set(const SamplerOverriddenState* samplerState,
                                const NonsamplerState& nonsamplerState,
                                ResetTimestamp currTimestamp) {
    if (samplerState) {
        fSamplerOverriddenState = *samplerState;
    }
    fNonsamplerState = nonsamplerState;
    fResetTimestamp = currTimestamp;
}

GrGLSurfaceInfo GrGLTextureSpecToSurfaceInfo(const GrGLTextureSpec& glSpec,
                                             uint32_t sampleCount,
                                             uint32_t levelCount,
                                             GrProtected isProtected) {
    FfiGlTextureSpecFields spec{glSpec.fTarget, glSpec.fFormat};
    FfiGlSurfaceInfoFields out = skia_rs_ganesh_gl_core_texture_spec_to_surface_info(
            spec, sampleCount, levelCount, isProtected == GrProtected::kYes);
    GrGLSurfaceInfo info;
    info.fSampleCount = out.sample_count;
    info.fLevelCount = out.level_count;
    info.fProtected = out.is_protected ? GrProtected::kYes : GrProtected::kNo;
    info.fTarget = out.target;
    info.fFormat = out.format;
    return info;
}

// ============================================================================
// GrGLExtensions.cpp
// ============================================================================

GrGLExtensions::GrGLExtensions(const GrGLExtensions& that) {
    *this = that;
}

GrGLExtensions& GrGLExtensions::operator=(const GrGLExtensions& that) {
    if (this != &that) {
        fStrings = that.fStrings;
        fInitialized = that.fInitialized;
    }
    return *this;
}

bool GrGLExtensions::init(GrGLStandard standard,
                          GrGLFunction<GrGLGetStringFn> getString,
                          GrGLFunction<GrGLGetStringiFn> getStringi,
                          GrGLFunction<GrGLGetIntegervFn> getIntegerv,
                          GrGLFunction<GrEGLQueryStringFn> queryString,
                          GrEGLDisplay eglDisplay) {
    fInitialized = false;
    fStrings.clear();

    if (!getString) {
        return false;
    }

    const GrGLubyte* verString = getString(GR_GL_VERSION);
    GrGLVersion version = GrGLGetVersionFromString((const char*)verString);
    if (GR_GL_INVALID_VER == version) {
        return false;
    }

    bool indexed = skia_rs_ganesh_gl_core_should_use_indexed_extensions(
            static_cast<uint32_t>(standard), version);

    if (indexed) {
        if (!getStringi || !getIntegerv) {
            return false;
        }
        GrGLint extensionCnt = 0;
        getIntegerv(GR_GL_NUM_EXTENSIONS, &extensionCnt);
        fStrings.push_back_n(extensionCnt);
        for (int i = 0; i < extensionCnt; ++i) {
            const char* ext = (const char*)getStringi(GR_GL_EXTENSIONS, i);
            fStrings[i] = ext;
        }
    } else {
        const char* extensions = (const char*)getString(GR_GL_EXTENSIONS);
        if (!extensions) {
            return false;
        }
        skia_rs_ganesh_gl_core_parse_space_sep_extensions(
                extensions, emit_extension_cb, &fStrings);
    }

    if (queryString) {
        const char* extensions = queryString(eglDisplay, GR_EGL_EXTENSIONS);
        skia_rs_ganesh_gl_core_parse_space_sep_extensions(
                extensions, emit_extension_cb, &fStrings);
    }

    if (!fStrings.empty()) {
        SkTQSort(fStrings.begin(), fStrings.end(), extension_compare);
    }
    fInitialized = true;
    return true;
}

bool GrGLExtensions::has(const char ext[]) const {
    SkASSERT(fInitialized);
    return find_ext_in_sorted(fStrings, ext) >= 0;
}

bool GrGLExtensions::remove(const char ext[]) {
    SkASSERT(fInitialized);
    int idx = find_ext_in_sorted(fStrings, ext);
    if (idx < 0) {
        return false;
    }
    fStrings.removeShuffle(idx);
    if (idx != fStrings.size()) {
        SkTInsertionSort(fStrings.begin() + idx, fStrings.size() - idx, extension_compare);
    }
    return true;
}

void GrGLExtensions::add(const char ext[]) {
    const size_t n = static_cast<size_t>(fStrings.size());
    std::vector<const uint8_t*> ptrs(n);
    std::vector<size_t> lens(n);
    for (size_t i = 0; i < n; ++i) {
        ptrs[i] = reinterpret_cast<const uint8_t*>(fStrings[i].c_str());
        lens[i] = fStrings[i].size();
    }
    int32_t pos = skia_rs_ganesh_gl_core_find_extension_insert_pos(
            ptrs.data(), lens.data(), n, ext);
    if (pos >= 0) {
        fStrings.emplace_back(ext);
        SkTInsertionSort(fStrings.begin(), fStrings.size(), extension_compare);
    }
}

#ifdef SK_ENABLE_DUMP_GPU
void GrGLExtensions::dumpJSON(SkJSONWriter* writer) const {
    writer->beginArray();
    for (int i = 0; i < fStrings.size(); ++i) {
        writer->appendString(fStrings[i]);
    }
    writer->endArray();
}
#else
void GrGLExtensions::dumpJSON(SkJSONWriter* writer) const {}
#endif

// ============================================================================
// GrGLBackendSurface.cpp
// ============================================================================

class GrGLBackendFormatData final : public GrBackendFormatData {
public:
    GrGLBackendFormatData(GrGLenum format) : fGLFormat(format) {}

    GrGLenum asEnum() const { return fGLFormat; }

private:
    SkTextureCompressionType compressionType() const override {
        return static_cast<SkTextureCompressionType>(
                skia_rs_ganesh_gl_core_format_enum_to_compression_type(fGLFormat));
    }

    size_t bytesPerBlock() const override {
        return GrGLFormatBytesPerBlock(GrGLFormatFromGLEnum(fGLFormat));
    }

    int stencilBits() const override {
        return GrGLFormatStencilBits(GrGLFormatFromGLEnum(fGLFormat));
    }

    uint32_t channelMask() const override {
        return GrGLFormatChannels(GrGLFormatFromGLEnum(fGLFormat));
    }

    GrColorFormatDesc desc() const override {
        return GrGLFormatDesc(GrGLFormatFromGLEnum(fGLFormat));
    }

    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
        if (auto otherGL = static_cast<const GrGLBackendFormatData*>(that)) {
            return fGLFormat == otherGL->fGLFormat;
        }
        return false;
    }

    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        return GrGLFormatToStr(fGLFormat);
#else
        return "";
#endif
    }

    void copyTo(AnyFormatData& formatData) const override {
        formatData.emplace<GrGLBackendFormatData>(fGLFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kOpenGL; }
#endif

    GrGLenum fGLFormat;
};

static const GrGLBackendFormatData* get_and_cast_data(const GrBackendFormat& format) {
    auto data = GrBackendSurfacePriv::GetBackendData(format);
    SkASSERT(!data || data->type() == GrBackendApi::kOpenGL);
    return static_cast<const GrGLBackendFormatData*>(data);
}

namespace GrBackendFormats {
GrBackendFormat MakeGL(GrGLenum format, GrGLenum target) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            gl_target_to_gr_target(target), GrBackendApi::kOpenGL, GrGLBackendFormatData(format));
}

GrBackendFormat MakeGL(GrGLenum format) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D, GrBackendApi::kOpenGL, GrGLBackendFormatData(format));
}

GrBackendFormat MakeGLExternal() {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::kExternal,
            GrBackendApi::kOpenGL,
            GrGLBackendFormatData(skia_rs_ganesh_gl_core_external_backend_format_enum()));
}

GrGLFormat AsGLFormat(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kOpenGL) {
        const GrGLBackendFormatData* data = get_and_cast_data(format);
        SkASSERT(data);
        return GrGLFormatFromGLEnum(data->asEnum());
    }
    return GrGLFormat::kUnknown;
}

GrGLenum AsGLFormatEnum(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kOpenGL) {
        const GrGLBackendFormatData* data = get_and_cast_data(format);
        SkASSERT(data);
        return data->asEnum();
    }
    return 0;
}
}  // namespace GrBackendFormats

GrGLBackendTextureData::GrGLBackendTextureData(const GrGLTextureInfo& info,
                                               sk_sp<GrGLTextureParameters> params)
        : fGLInfo(info, params) {}

void GrGLBackendTextureData::copyTo(AnyTextureData& textureData) const {
    textureData.emplace<GrGLBackendTextureData>(fGLInfo.info(), fGLInfo.refParameters());
}

bool GrGLBackendTextureData::isProtected() const { return fGLInfo.isProtected(); }

#if defined(GPU_TEST_UTILS)
bool GrGLBackendTextureData::equal(const GrBackendTextureData* that) const {
    SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
    if (auto otherGL = static_cast<const GrGLBackendTextureData*>(that)) {
        return fGLInfo.info() == otherGL->fGLInfo.info();
    }
    return false;
}
#endif

bool GrGLBackendTextureData::isSameTexture(const GrBackendTextureData* that) const {
    SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
    if (auto otherGL = static_cast<const GrGLBackendTextureData*>(that)) {
        return fGLInfo.info().fID == otherGL->fGLInfo.info().fID;
    }
    return false;
}

GrBackendFormat GrGLBackendTextureData::getBackendFormat() const {
    return GrBackendFormats::MakeGL(fGLInfo.info().fFormat, fGLInfo.info().fTarget);
}

static const GrGLBackendTextureData* get_and_cast_data(const GrBackendTexture& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kOpenGL);
    return static_cast<const GrGLBackendTextureData*>(data);
}

static GrGLBackendTextureData* get_and_cast_data(GrBackendTexture* texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kOpenGL);
    return static_cast<GrGLBackendTextureData*>(data);
}

namespace GrBackendTextures {
GrBackendTexture MakeGL(int width,
                        int height,
                        skgpu::Mipmapped mipped,
                        const GrGLTextureInfo& glInfo,
                        std::string_view label) {
    auto tex = GrBackendSurfacePriv::MakeGrBackendTexture(
            width,
            height,
            label,
            mipped,
            GrBackendApi::kOpenGL,
            gl_target_to_gr_target(glInfo.fTarget),
            GrGLBackendTextureData(glInfo, sk_make_sp<GrGLTextureParameters>()));
    GLTextureParametersModified(&tex);
    return tex;
}

GrBackendTexture MakeGL(int width,
                        int height,
                        skgpu::Mipmapped mipped,
                        const GrGLTextureInfo& glInfo,
                        sk_sp<GrGLTextureParameters> params,
                        std::string_view label) {
    return GrBackendSurfacePriv::MakeGrBackendTexture(width,
                                                      height,
                                                      label,
                                                      mipped,
                                                      GrBackendApi::kOpenGL,
                                                      gl_target_to_gr_target(glInfo.fTarget),
                                                      GrGLBackendTextureData(glInfo, params));
}

bool GetGLTextureInfo(const GrBackendTexture& tex, GrGLTextureInfo* outInfo) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kOpenGL) {
        return false;
    }
    const GrGLBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    *outInfo = data->info().info();
    return true;
}

void GLTextureParametersModified(GrBackendTexture* tex) {
    if (tex && tex->isValid() && tex->backend() == GrBackendApi::kOpenGL) {
        GrGLBackendTextureData* data = get_and_cast_data(tex);
        SkASSERT(data);
        data->info().parameters()->invalidate();
    }
}
}  // namespace GrBackendTextures

class GrGLBackendRenderTargetData final : public GrBackendRenderTargetData {
public:
    GrGLBackendRenderTargetData(GrGLFramebufferInfo info) : fGLInfo(info) {}

    GrGLFramebufferInfo info() const { return fGLInfo; }

private:
    GrBackendFormat getBackendFormat() const override {
        return GrBackendFormats::MakeGL(fGLInfo.fFormat, GR_GL_TEXTURE_NONE);
    }

    bool isProtected() const override { return fGLInfo.isProtected(); }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendRenderTargetData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
        if (auto otherGL = static_cast<const GrGLBackendRenderTargetData*>(that)) {
            return fGLInfo == otherGL->fGLInfo;
        }
        return false;
    }
#endif

    void copyTo(AnyRenderTargetData& rtData) const override {
        rtData.emplace<GrGLBackendRenderTargetData>(fGLInfo);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kOpenGL; }
#endif

    GrGLFramebufferInfo fGLInfo;
};

static const GrGLBackendRenderTargetData* get_and_cast_data(const GrBackendRenderTarget& rt) {
    auto data = GrBackendSurfacePriv::GetBackendData(rt);
    SkASSERT(!data || data->type() == GrBackendApi::kOpenGL);
    return static_cast<const GrGLBackendRenderTargetData*>(data);
}

namespace GrBackendRenderTargets {
GrBackendRenderTarget MakeGL(
        int width, int height, int sampleCnt, int stencilBits, const GrGLFramebufferInfo& glInfo) {
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            skia_rs_ganesh_gl_core_backend_rt_sample_count(sampleCnt),
            stencilBits,
            GrBackendApi::kOpenGL,
            /*framebufferOnly=*/false,
            GrGLBackendRenderTargetData(glInfo));
}

bool GetGLFramebufferInfo(const GrBackendRenderTarget& rt, GrGLFramebufferInfo* outInfo) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kOpenGL) {
        return false;
    }
    const GrGLBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    *outInfo = data->info();
    return true;
}
}  // namespace GrBackendRenderTargets
