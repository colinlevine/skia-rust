/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-ganesh-gl-core`:
//   - GrGLUtil, GrGLGLSL, GrGLTypesPriv, GrGLBackendSurface, GrGLExtensions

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
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_core.h"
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

const uint8_t* proc_get_string(const void* iface, uint32_t name) {
    return static_cast<const GrGLInterface*>(iface)->fFunctions.fGetString(name);
}

constexpr SkiaRsGlCoreProcs kUtilCoreProcs{proc_get_string, nullptr, nullptr, nullptr, nullptr};

#ifndef SKIA_RS_U_SkiaRsGlDriverInfo_anonymous_to_ffi_driver_info__b2039a
#define SKIA_RS_U_SkiaRsGlDriverInfo_anonymous_to_ffi_driver_info__b2039a
SkiaRsGlDriverInfo to_ffi_driver_info(const GrGLDriverInfo& i) {
    return {static_cast<uint32_t>(i.fStandard), i.fVersion, i.fGLSLVersion,
            static_cast<uint32_t>(i.fVendor), static_cast<uint32_t>(i.fRenderer),
            static_cast<uint32_t>(i.fDriver), i.fDriverVersion,
            static_cast<uint32_t>(i.fANGLEBackend), static_cast<uint32_t>(i.fANGLEVendor),
            static_cast<uint32_t>(i.fANGLERenderer), static_cast<uint32_t>(i.fANGLEDriver),
            i.fANGLEDriverVersion, static_cast<uint32_t>(i.fWebGLVendor),
            static_cast<uint32_t>(i.fWebGLRenderer), i.fIsOverCommandBuffer,
            i.fIsRunningOverVirgl};
}
#endif

GrGLDriverInfo from_ffi_driver_info(const SkiaRsGlDriverInfo& in) {
    GrGLDriverInfo o;
    o.fStandard = static_cast<GrGLStandard>(in.standard);
    o.fVersion = in.version;
    o.fGLSLVersion = in.glsl_version;
    o.fVendor = static_cast<GrGLVendor>(in.vendor);
    o.fRenderer = static_cast<GrGLRenderer>(in.renderer);
    o.fDriver = static_cast<GrGLDriver>(in.driver);
    o.fDriverVersion = in.driver_version;
    o.fANGLEBackend = static_cast<GrGLANGLEBackend>(in.angle_backend);
    o.fANGLEVendor = static_cast<GrGLVendor>(in.angle_vendor);
    o.fANGLERenderer = static_cast<GrGLRenderer>(in.angle_renderer);
    o.fANGLEDriver = static_cast<GrGLDriver>(in.angle_driver);
    o.fANGLEDriverVersion = in.angle_driver_version;
    o.fWebGLVendor = static_cast<GrGLVendor>(in.webgl_vendor);
    o.fWebGLRenderer = static_cast<GrGLRenderer>(in.webgl_renderer);
    o.fIsOverCommandBuffer = in.is_over_command_buffer;
    o.fIsRunningOverVirgl = in.is_running_over_virgl;
    return o;
}

inline bool extension_compare(const SkString& a, const SkString& b) {
    return strcmp(a.c_str(), b.c_str()) < 0;
}

void emit_extension_cb(void* ctx, const uint8_t* data, size_t len) {
    static_cast<TArray<SkString>*>(ctx)->push_back().set(reinterpret_cast<const char*>(data), len);
}

int query_ext_list(const TArray<SkString>& strings, const char ext[], bool insertPos) {
    const size_t n = static_cast<size_t>(strings.size());
    if (!insertPos && n == 0) { return -1; }
    std::vector<const uint8_t*> ptrs(n);
    std::vector<size_t> lens(n);
    for (size_t i = 0; i < n; ++i) {
        ptrs[i] = reinterpret_cast<const uint8_t*>(strings[i].c_str());
        lens[i] = strings[i].size();
    }
    return insertPos
                   ? skia_rs_ganesh_gl_core_find_extension_insert_pos(ptrs.data(), lens.data(), n, ext)
                   : skia_rs_ganesh_gl_core_find_extension_sorted(ptrs.data(), lens.data(), n, ext);
}

GrTextureType gl_target_to_gr_target(GrGLenum target) {
    int32_t res = skia_rs_ganesh_gl_core_target_to_gr_target(target);
    if (res < 0) { SkUNREACHABLE; }
    return static_cast<GrTextureType>(res);
}

void apply_sampler_state(GrGLTextureParameters::SamplerOverriddenState* dst,
                         const SkiaRsGlSamplerOverriddenState& s) {
    dst->fMinFilter = s.min_filter;
    dst->fMagFilter = s.mag_filter;
    dst->fWrapS = s.wrap_s;
    dst->fWrapT = s.wrap_t;
    dst->fMinLOD = s.min_lod;
    dst->fMaxLOD = s.max_lod;
    dst->fMaxAniso = s.max_aniso;
    dst->fBorderColorInvalid = s.border_color_invalid;
}

void apply_nonsampler_state(GrGLTextureParameters::NonsamplerState* dst,
                            const SkiaRsGlNonsamplerState& s) {
    dst->fBaseMipMapLevel = s.base_mipmap_level;
    dst->fMaxMipmapLevel = s.max_mipmap_level;
    dst->fSwizzleIsRGBA = s.swizzle_is_rgba;
}

}  // namespace

// ============================================================================
// GrGLUtil.cpp / GrGLGLSL.cpp / GrGLTypesPriv.cpp
// ============================================================================

#if GR_GL_LOG_CALLS
bool gLogCallsGL = !!(GR_GL_LOG_CALLS_START);
#endif
#if GR_GL_CHECK_ERROR
bool gCheckErrorGL = !!(GR_GL_CHECK_ERROR_START);
#endif

GrGLStandard GrGLGetStandardInUseFromString(const char* versionString) {
    if (!versionString) { SkDebugf("nullptr GL version string."); return kNone_GrGLStandard; }
    return static_cast<GrGLStandard>(skia_rs_ganesh_gl_core_get_standard_from_string(versionString));
}

GrGLVersion GrGLGetVersionFromString(const char* versionString) {
    if (!versionString) { SkDebugf("nullptr GL version string."); return GR_GL_INVALID_VER; }
    return skia_rs_ganesh_gl_core_get_version_from_string(versionString);
}

GrGLVersion GrGLGetVersion(const GrGLInterface* gl) {
    SkASSERT(gl);
    const GrGLubyte* v;
    GR_GL_CALL_RET(gl, v, GetString(GR_GL_VERSION));
    return GrGLGetVersionFromString(reinterpret_cast<const char*>(v));
}

GrGLDriverInfo GrGLGetDriverInfo(const GrGLInterface* interface) {
    if (!interface) { return {}; }
    SkASSERT(interface->fStandard != kNone_GrGLStandard);
#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    return from_ffi_driver_info(skia_rs_ganesh_gl_core_get_driver_info(
            static_cast<uint32_t>(interface->fStandard),
            &kUtilCoreProcs,
            interface,
            interface->fExtensions.has("GL_NV_path_rendering"),
            interface->fExtensions.has("WEBGL_debug_renderer_info"),
            kIsAndroid));
}

GrGLenum GrToGLStencilFunc(GrStencilTest test) {
    SkASSERT(test < (GrStencilTest)kGrStencilTestCount);
    return skia_rs_ganesh_gl_core_to_stencil_func(static_cast<uint16_t>(test));
}

bool GrGLFormatIsCompressed(GrGLFormat format) {
    return skia_rs_ganesh_gl_core_format_is_compressed(static_cast<uint32_t>(format));
}

bool GrGLGetGLSLGeneration(const GrGLDriverInfo& info, SkSL::GLSLGeneration* generation) {
    SkASSERT(generation);
    SkiaRsGlDriverInfo ffi = to_ffi_driver_info(info);
    uint32_t outGen = 0;
    if (!skia_rs_ganesh_gl_core_get_glsl_generation(&ffi, &outGen)) {
        if (info.fGLSLVersion == GR_GLSL_INVALID_VER) { return false; }
        SK_ABORT("Unknown GL Standard");
    }
    *generation = static_cast<SkSL::GLSLGeneration>(outGen);
    return true;
}

GrGLTextureParameters::SamplerOverriddenState::SamplerOverriddenState() {
    apply_sampler_state(this, skia_rs_ganesh_gl_core_sampler_state_default());
}
void GrGLTextureParameters::SamplerOverriddenState::invalidate() {
    apply_sampler_state(this, skia_rs_ganesh_gl_core_sampler_state_invalidated());
}
GrGLTextureParameters::NonsamplerState::NonsamplerState() {
    apply_nonsampler_state(this, skia_rs_ganesh_gl_core_nonsampler_state_default());
}
void GrGLTextureParameters::NonsamplerState::invalidate() {
    apply_nonsampler_state(this, skia_rs_ganesh_gl_core_nonsampler_state_invalidated());
}
void GrGLTextureParameters::invalidate() {
    fSamplerOverriddenState.invalidate();
    fNonsamplerState.invalidate();
}
void GrGLTextureParameters::set(const SamplerOverriddenState* samplerState,
                                const NonsamplerState& nonsamplerState,
                                ResetTimestamp currTimestamp) {
    if (samplerState) { fSamplerOverriddenState = *samplerState; }
    fNonsamplerState = nonsamplerState;
    fResetTimestamp = currTimestamp;
}

GrGLSurfaceInfo GrGLTextureSpecToSurfaceInfo(const GrGLTextureSpec& glSpec,
                                             uint32_t sampleCount,
                                             uint32_t levelCount,
                                             GrProtected isProtected) {
    auto out = skia_rs_ganesh_gl_core_texture_spec_to_surface_info(
            {glSpec.fTarget, glSpec.fFormat}, sampleCount, levelCount, isProtected == GrProtected::kYes);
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

GrGLExtensions::GrGLExtensions(const GrGLExtensions& that) { *this = that; }
GrGLExtensions& GrGLExtensions::operator=(const GrGLExtensions& that) {
    if (this != &that) { fStrings = that.fStrings; fInitialized = that.fInitialized; }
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
    if (!getString) { return false; }
    GrGLVersion version = GrGLGetVersionFromString(
            reinterpret_cast<const char*>(getString(GR_GL_VERSION)));
    if (GR_GL_INVALID_VER == version) { return false; }

    if (skia_rs_ganesh_gl_core_should_use_indexed_extensions(
                static_cast<uint32_t>(standard), version)) {
        if (!getStringi || !getIntegerv) { return false; }
        GrGLint cnt = 0;
        getIntegerv(GR_GL_NUM_EXTENSIONS, &cnt);
        fStrings.push_back_n(cnt);
        for (int i = 0; i < cnt; ++i) {
            fStrings[i] = reinterpret_cast<const char*>(getStringi(GR_GL_EXTENSIONS, i));
        }
    } else {
        const char* exts = reinterpret_cast<const char*>(getString(GR_GL_EXTENSIONS));
        if (!exts) { return false; }
        skia_rs_ganesh_gl_core_parse_space_sep_extensions(exts, emit_extension_cb, &fStrings);
    }
    if (queryString) {
        skia_rs_ganesh_gl_core_parse_space_sep_extensions(
                queryString(eglDisplay, GR_EGL_EXTENSIONS), emit_extension_cb, &fStrings);
    }
    if (!fStrings.empty()) { SkTQSort(fStrings.begin(), fStrings.end(), extension_compare); }
    fInitialized = true;
    return true;
}

bool GrGLExtensions::has(const char ext[]) const {
    SkASSERT(fInitialized);
    return query_ext_list(fStrings, ext, false) >= 0;
}

bool GrGLExtensions::remove(const char ext[]) {
    SkASSERT(fInitialized);
    int idx = query_ext_list(fStrings, ext, false);
    if (idx < 0) { return false; }
    fStrings.removeShuffle(idx);
    if (idx != fStrings.size()) {
        SkTInsertionSort(fStrings.begin() + idx, fStrings.size() - idx, extension_compare);
    }
    return true;
}

void GrGLExtensions::add(const char ext[]) {
    if (query_ext_list(fStrings, ext, true) >= 0) {
        fStrings.emplace_back(ext);
        SkTInsertionSort(fStrings.begin(), fStrings.size(), extension_compare);
    }
}

#ifdef SK_ENABLE_DUMP_GPU
void GrGLExtensions::dumpJSON(SkJSONWriter* writer) const {
    writer->beginArray();
    for (int i = 0; i < fStrings.size(); ++i) { writer->appendString(fStrings[i]); }
    writer->endArray();
}
#else
void GrGLExtensions::dumpJSON(SkJSONWriter*) const {}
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
    size_t bytesPerBlock() const override { return GrGLFormatBytesPerBlock(GrGLFormatFromGLEnum(fGLFormat)); }
    int stencilBits() const override { return GrGLFormatStencilBits(GrGLFormatFromGLEnum(fGLFormat)); }
    uint32_t channelMask() const override { return GrGLFormatChannels(GrGLFormatFromGLEnum(fGLFormat)); }
    GrColorFormatDesc desc() const override { return GrGLFormatDesc(GrGLFormatFromGLEnum(fGLFormat)); }
    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
        auto o = static_cast<const GrGLBackendFormatData*>(that);
        return o && fGLFormat == o->fGLFormat;
    }
    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        return GrGLFormatToStr(fGLFormat);
#else
        return "";
#endif
    }
    void copyTo(AnyFormatData& d) const override { d.emplace<GrGLBackendFormatData>(fGLFormat); }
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
            GrTextureType::kExternal, GrBackendApi::kOpenGL,
            GrGLBackendFormatData(skia_rs_ganesh_gl_core_external_backend_format_enum()));
}
GrGLFormat AsGLFormat(const GrBackendFormat& format) {
    return (format.isValid() && format.backend() == GrBackendApi::kOpenGL)
                   ? GrGLFormatFromGLEnum(get_and_cast_data(format)->asEnum())
                   : GrGLFormat::kUnknown;
}
GrGLenum AsGLFormatEnum(const GrBackendFormat& format) {
    return (format.isValid() && format.backend() == GrBackendApi::kOpenGL)
                   ? get_and_cast_data(format)->asEnum()
                   : 0;
}
}  // namespace GrBackendFormats

GrGLBackendTextureData::GrGLBackendTextureData(const GrGLTextureInfo& info,
                                               sk_sp<GrGLTextureParameters> params)
        : fGLInfo(info, params) {}
void GrGLBackendTextureData::copyTo(AnyTextureData& d) const {
    d.emplace<GrGLBackendTextureData>(fGLInfo.info(), fGLInfo.refParameters());
}
bool GrGLBackendTextureData::isProtected() const { return fGLInfo.isProtected(); }
#if defined(GPU_TEST_UTILS)
bool GrGLBackendTextureData::equal(const GrBackendTextureData* that) const {
    SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
    auto o = static_cast<const GrGLBackendTextureData*>(that);
    return o && fGLInfo.info() == o->fGLInfo.info();
}
#endif
bool GrGLBackendTextureData::isSameTexture(const GrBackendTextureData* that) const {
    SkASSERT(!that || that->type() == GrBackendApi::kOpenGL);
    auto o = static_cast<const GrGLBackendTextureData*>(that);
    return o && fGLInfo.info().fID == o->fGLInfo.info().fID;
}
GrBackendFormat GrGLBackendTextureData::getBackendFormat() const {
    return GrBackendFormats::MakeGL(fGLInfo.info().fFormat, fGLInfo.info().fTarget);
}

static const GrGLBackendTextureData* get_and_cast_data(const GrBackendTexture& tex) {
    auto d = GrBackendSurfacePriv::GetBackendData(tex);
    SkASSERT(!d || d->type() == GrBackendApi::kOpenGL);
    return static_cast<const GrGLBackendTextureData*>(d);
}
static GrGLBackendTextureData* get_and_cast_data(GrBackendTexture* tex) {
    auto d = GrBackendSurfacePriv::GetBackendData(tex);
    SkASSERT(!d || d->type() == GrBackendApi::kOpenGL);
    return static_cast<GrGLBackendTextureData*>(d);
}

namespace GrBackendTextures {
GrBackendTexture MakeGL(int width, int height, skgpu::Mipmapped mipped,
                        const GrGLTextureInfo& glInfo, std::string_view label) {
    auto tex = GrBackendSurfacePriv::MakeGrBackendTexture(
            width, height, label, mipped, GrBackendApi::kOpenGL,
            gl_target_to_gr_target(glInfo.fTarget),
            GrGLBackendTextureData(glInfo, sk_make_sp<GrGLTextureParameters>()));
    GLTextureParametersModified(&tex);
    return tex;
}
GrBackendTexture MakeGL(int width, int height, skgpu::Mipmapped mipped,
                        const GrGLTextureInfo& glInfo, sk_sp<GrGLTextureParameters> params,
                        std::string_view label) {
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            width, height, label, mipped, GrBackendApi::kOpenGL,
            gl_target_to_gr_target(glInfo.fTarget), GrGLBackendTextureData(glInfo, params));
}
bool GetGLTextureInfo(const GrBackendTexture& tex, GrGLTextureInfo* outInfo) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kOpenGL) { return false; }
    *outInfo = get_and_cast_data(tex)->info().info();
    return true;
}
void GLTextureParametersModified(GrBackendTexture* tex) {
    if (tex && tex->isValid() && tex->backend() == GrBackendApi::kOpenGL) {
        get_and_cast_data(tex)->info().parameters()->invalidate();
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
        auto o = static_cast<const GrGLBackendRenderTargetData*>(that);
        return o && fGLInfo == o->fGLInfo;
    }
#endif
    void copyTo(AnyRenderTargetData& d) const override {
        d.emplace<GrGLBackendRenderTargetData>(fGLInfo);
    }
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kOpenGL; }
#endif
    GrGLFramebufferInfo fGLInfo;
};

namespace GrBackendRenderTargets {
GrBackendRenderTarget MakeGL(int width, int height, int sampleCnt, int stencilBits,
                             const GrGLFramebufferInfo& glInfo) {
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width, height, skia_rs_ganesh_gl_core_backend_rt_sample_count(sampleCnt),
            stencilBits, GrBackendApi::kOpenGL, false, GrGLBackendRenderTargetData(glInfo));
}
bool GetGLFramebufferInfo(const GrBackendRenderTarget& rt, GrGLFramebufferInfo* outInfo) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kOpenGL) { return false; }
    auto d = static_cast<const GrGLBackendRenderTargetData*>(
            GrBackendSurfacePriv::GetBackendData(rt));
    SkASSERT(d);
    *outInfo = d->info();
    return true;
}
}  // namespace GrBackendRenderTargets
